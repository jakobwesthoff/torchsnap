// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Favicon file storage for the website metadata service.
//!
//! Single `FileStorage` instance that handles both raster favicons
//! (converted to WebP via `icon_processing::process_icon`) and raw
//! favicons (SVG, exotic formats stored as-is). The file extension
//! is chosen at store time and recorded in the metadata DB so
//! resolution is a direct lookup — no filesystem probing needed.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::ImageReader;

use super::favicon_url::HOST_FAVICON_EXTENSIONS;
use crate::icons;
use crate::runtime::{DecodeSource, ImageDecodeError, ImagePool};
use crate::storage::{FileStorage, StorageKey};

/// File extension used for raster favicons converted to WebP.
const WEBP_EXT: &str = "webp";

/// How long a favicon decode may take, queue time included, before the
/// pool counts as unavailable.
const DECODE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the store refuses to decode after the pool was unavailable.
/// A lookup in that time costs no wait, and a pool that recovers is used
/// again after it.
pub const STALL_WINDOW: Duration = Duration::from_secs(60);

// =========================================================
// FaviconStore
// =========================================================

impl StoreOutcome {
    /// The stored favicon, if the outcome is one.
    pub fn stored(self) -> Option<StoredFavicon> {
        match self {
            Self::Stored(stored) => Some(stored),
            Self::Unstorable | Self::Hung | Self::Unavailable => None,
        }
    }
}

/// What the decode step of [`FaviconStore::store`] made of the bytes.
enum Decoded {
    Stored(StoredFavicon),
    /// The decoder does not take the bytes, as for an SVG.
    NotRaster,
    Unavailable,
    /// A decode of these bytes started and did not end.
    Hung,
}

/// Manages favicon image files on disk.
///
/// All favicons live in a single sharded directory:
/// ```text
/// <base_dir>/<first-2-hex>/<full-hash>.<ext>
/// ```
///
/// Raster images (PNG, ICO, JPEG, etc.) are decoded and re-encoded
/// as WebP for consistent sizing and format. SVGs and other formats
/// the `image` crate can't decode are stored with their original
/// extension.
pub struct FaviconStore {
    storage: FileStorage,
    /// Where website bytes are decoded. A decode of a picture that a
    /// website served can run for a very long time.
    pool: &'static ImagePool,
    decode_timeout: Duration,
    stall_window: Duration,
    /// Until when decoding is refused, after the pool was unavailable.
    stalled_until: Mutex<Option<Instant>>,
    /// Decodes sniffed raster bytes to WebP. Replaced in tests to make
    /// a decode hang or panic.
    decoder: Decoder,
    /// How the store waits for a decode, when a test replaces the clock
    /// with signals.
    waiter: Option<Waiter>,
    /// The keys of favicons whose decode started and did not end in time.
    /// Their bytes hang the decoder, so they are never decoded again in
    /// this process.
    hung: Mutex<std::collections::HashSet<String>>,
    /// The share of the image pool each stored favicon's website takes, by
    /// key, for the launcher's decode of the stored file. Learned when a
    /// favicon is stored and when the metadata cache names one.
    websites: Mutex<HashMap<String, DecodeSource>>,
}

/// Decodes `bytes` of the given `format` and encodes them as WebP; `None`
/// when they do not decode.
type Waiter = std::sync::Arc<
    dyn Fn(
            &std::sync::mpsc::Receiver<Option<Vec<u8>>>,
            &crate::runtime::JobProbe,
        ) -> Result<Option<Vec<u8>>, std::sync::mpsc::RecvTimeoutError>
        + Send
        + Sync,
>;

type Decoder = std::sync::Arc<dyn Fn(&[u8], image::ImageFormat) -> Option<Vec<u8>> + Send + Sync>;

/// The widest and tallest favicon that is decoded, and the most memory a
/// decode may allocate. The launcher refuses an icon beyond 1024 pixels
/// the same way.
const MAX_FAVICON_EDGE: u32 = 1024;
const MAX_FAVICON_ALLOC: u64 = 64 * 1024 * 1024;

/// How many favicons that hung a decoder are remembered. At the cap a
/// further hang is not remembered, which is intended: each hang holds an
/// image pool thread for good, so two of them already stop all decoding,
/// and a thousand remembered hangs bound the memory of a flood of them.
const MAX_HUNG_FAVICONS: usize = 1024;

/// How many favicons' websites the store keeps. Past it a favicon's
/// website is not learned and the launcher decodes the favicon in a share
/// of its own, which bounds the memory a flood of lookups can take.
const MAX_KNOWN_WEBSITES: usize = 4096;

fn decode_to_webp(bytes: &[u8], format: image::ImageFormat) -> Option<Vec<u8>> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_FAVICON_EDGE);
    limits.max_image_height = Some(MAX_FAVICON_EDGE);
    limits.max_alloc = Some(MAX_FAVICON_ALLOC);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    icons::process_icon(img).ok()
}

/// What [`FaviconStore::store`] made of a favicon.
pub enum StoreOutcome {
    /// The favicon is on disk.
    Stored(StoredFavicon),
    /// The bytes could not be stored. Asking again gives the same answer.
    Unstorable,
    /// The bytes hang the decoder, now or at an earlier ask. Asking again
    /// gives the same answer, and a search for another favicon of the same
    /// site should not go on, since it would hand the same kind of input to
    /// the next thread.
    Hung,
    /// The image pool did not decode in time, refused the job or is in
    /// its stall window. Asking again later may succeed, so the answer
    /// must not be kept as "no favicon".
    Unavailable,
}

/// Result of storing a favicon, containing the information needed
/// to persist in the metadata DB and resolve later.
pub struct StoredFavicon {
    /// The `StorageKey` hex string (blake3 hash of the favicon URL).
    pub key: String,
    /// File extension used for this favicon (e.g. "webp", "svg").
    pub ext: String,
    /// Absolute filesystem path to the stored file.
    // Sibling of `key` and `ext` above, which `WebsiteMetadataService`
    // persists to the metadata DB; this module's own tests read `path`
    // directly to assert the file was written.
    #[allow(dead_code)]
    pub path: String,
}

impl FaviconStore {
    /// Create a new store rooted at the given directory.
    pub fn new(base_dir: PathBuf) -> Self {
        Self::with_decode_pool(base_dir, ImagePool::shared(), DECODE_TIMEOUT, STALL_WINDOW)
    }

    /// A store that decodes on `pool`, waits `decode_timeout` for a decode
    /// and refuses to decode for `stall_window` after the pool was
    /// unavailable.
    pub fn with_decode_pool(
        base_dir: PathBuf,
        pool: &'static ImagePool,
        decode_timeout: Duration,
        stall_window: Duration,
    ) -> Self {
        Self {
            storage: FileStorage::new(base_dir),
            pool,
            decode_timeout,
            stall_window,
            stalled_until: Mutex::new(None),
            decoder: std::sync::Arc::new(decode_to_webp),
            waiter: None,
            hung: Mutex::new(std::collections::HashSet::new()),
            websites: Mutex::new(HashMap::new()),
        }
    }

    /// The same store with `waiter` in place of the timeout.
    #[cfg(test)]
    pub(crate) fn with_waiter(mut self, waiter: Waiter) -> Self {
        self.waiter = Some(waiter);
        self
    }

    /// The same store with `decoder` in place of the real one.
    #[cfg(test)]
    pub(crate) fn with_decoder(mut self, decoder: Decoder) -> Self {
        self.decoder = decoder;
        self
    }

    /// Store a favicon image, converting rasters to WebP where possible.
    ///
    /// Returns the storage key, extension, and path on success. The
    /// caller should persist `key` and `ext` in the metadata DB so
    /// `resolve()` can find the file later without probing.
    pub fn store(&self, favicon_url: &str, image_bytes: &[u8], content_type: &str) -> StoreOutcome {
        let key = StorageKey::new(favicon_url);
        self.learn_website(&key, favicon_url);

        // Try to decode as a raster image and convert to WebP for
        // consistent sizing and format across all cached favicons.
        match self.try_store_as_webp(&key, favicon_source(favicon_url), image_bytes) {
            Decoded::Stored(stored) => return StoreOutcome::Stored(stored),
            Decoded::Unavailable => return StoreOutcome::Unavailable,
            Decoded::Hung => return StoreOutcome::Hung,
            Decoded::NotRaster => {}
        }

        // Raster decode failed — store the raw bytes with an
        // extension derived from the content type.
        let ext = ext_from_content_type(content_type);
        self.store_raw(&key, image_bytes, &ext)
            .map_or(StoreOutcome::Unstorable, StoreOutcome::Stored)
    }

    /// Records that the favicon stored under `key_hex` came from
    /// `favicon_url`, so its decode takes the share of that website.
    pub fn learn_website(&self, key_hex: &str, favicon_url: &str) {
        let mut websites = self.websites.lock().expect("websites not poisoned");
        if websites.len() < MAX_KNOWN_WEBSITES || websites.contains_key(key_hex) {
            websites.insert(key_hex.to_owned(), favicon_source(favicon_url));
        }
    }

    /// The share of the image pool a decode of the favicon stored under
    /// `key_hex` takes: its website's, by host. `None` for a favicon this
    /// store has not learned in this process.
    pub fn website_of(&self, key_hex: &str) -> Option<DecodeSource> {
        self.websites
            .lock()
            .expect("websites not poisoned")
            .get(key_hex)
            .cloned()
    }

    /// Resolve a previously stored favicon to its filesystem path.
    ///
    /// The `ext` must match what was returned by `store()` — this is
    /// a direct lookup, not a probe.
    ///
    /// Both arguments can come from an icon URL a gadget wrote, so a key
    /// that is no hash or an extension the store never writes is `None`
    /// before any path is built.
    pub fn resolve(&self, key_hex: &str, ext: &str) -> Option<String> {
        let key = StorageKey::parse(key_hex)?;
        if !HOST_FAVICON_EXTENSIONS.contains(&ext) {
            return None;
        }
        let path = self.storage.resolve(&key, ext);
        if path.exists() {
            Some(path.to_string_lossy().into_owned())
        } else {
            None
        }
    }

    /// Total disk usage of all stored favicons (bytes).
    pub fn disk_usage(&self) -> u64 {
        self.storage.entries().map(|(_, _, meta)| meta.size).sum()
    }

    /// Remove all favicon files whose keys are not in the valid set.
    ///
    /// Called by the retention thread after evicting expired metadata
    /// rows from SQLite.
    pub fn cleanup(&self, valid_keys: &[String]) {
        let valid_set: std::collections::HashSet<&str> =
            valid_keys.iter().map(|k| k.as_str()).collect();
        self.websites
            .lock()
            .expect("websites not poisoned")
            .retain(|key, _| valid_set.contains(key.as_str()));

        for (key, ext, _meta) in self.storage.entries() {
            if !valid_set.contains(&*key)
                && let Err(error) = self.storage.delete(&key, &ext)
            {
                log::debug!("website metadata: remove an orphaned favicon: {error:#}");
            }
        }
    }

    /// Remove all stored favicon files, and forget that the pool was
    /// unavailable.
    pub fn clear(&self) {
        *self
            .stalled_until
            .lock()
            .expect("stalled_until not poisoned") = None;
        self.websites.lock().expect("websites not poisoned").clear();
        for (key, ext, _meta) in self.storage.entries() {
            if let Err(error) = self.storage.delete(&key, &ext) {
                log::debug!("website metadata: remove a cached favicon: {error:#}");
            }
        }
    }

    // ---------------------------------------------------------
    // Internal helpers
    // ---------------------------------------------------------

    /// Attempt to decode image bytes as a raster format and store
    /// as WebP. Bytes of no raster format (an SVG, say) or that do not
    /// decode are [`Decoded::NotRaster`]; a pool that cannot decode now is
    /// [`Decoded::Unavailable`].
    fn try_store_as_webp(
        &self,
        key: &StorageKey,
        source: DecodeSource,
        image_bytes: &[u8],
    ) -> Decoded {
        // Check if already cached.
        if self.storage.metadata(key, WEBP_EXT).is_some() {
            let path = self.storage.resolve(key, WEBP_EXT);
            return Decoded::Stored(StoredFavicon {
                key: key.to_string(),
                ext: WEBP_EXT.to_string(),
                path: path.to_string_lossy().into_owned(),
            });
        }

        if self.hung_on(key) {
            return Decoded::Hung;
        }

        // The format is sniffed here, on the caller, from the first bytes:
        // bytes of no raster format never reach the pool, so an SVG is
        // stored even while the pool is unavailable.
        let Ok(format) = image::guess_format(image_bytes) else {
            return Decoded::NotRaster;
        };

        if self.is_stalled() {
            return Decoded::Unavailable;
        }

        let bytes = image_bytes.to_vec();
        let decoder = std::sync::Arc::clone(&self.decoder);
        let timeout = self.decode_timeout;
        let waiter = self.waiter.clone();
        let webp = self.pool.run_blocking_with(
            source,
            move || decoder(&bytes, format),
            move |receiver, probe| match &waiter {
                Some(waiter) => waiter(receiver, probe),
                None => receiver.recv_timeout(timeout),
            },
        );
        let webp_bytes = match webp {
            Ok(Some(webp_bytes)) => webp_bytes,
            Ok(None) => return Decoded::NotRaster,
            Err(ImageDecodeError::TimedOut { hung: true }) => {
                // These bytes hang the decoder: leave them undecoded.
                self.remember_hung(key);
                log::warn!("website metadata: a favicon hangs the decoder");
                return Decoded::Hung;
            }
            Err(ImageDecodeError::TimedOut { hung: false }) => {
                self.stall();
                log::warn!("website metadata: a favicon waited too long for the image pool");
                return Decoded::Unavailable;
            }
            Err(ImageDecodeError::Refused) => {
                self.stall();
                log::warn!("website metadata: the image pool is full");
                return Decoded::Unavailable;
            }
            // A panic in the decoder is a property of these bytes, not
            // of the pool.
            Err(ImageDecodeError::Failed) => return Decoded::NotRaster,
        };

        if self.storage.store(key, &webp_bytes, WEBP_EXT).is_err() {
            return Decoded::NotRaster;
        }
        let path = self.storage.resolve(key, WEBP_EXT);

        Decoded::Stored(StoredFavicon {
            key: key.to_string(),
            ext: WEBP_EXT.to_string(),
            path: path.to_string_lossy().into_owned(),
        })
    }

    fn hung_on(&self, key: &StorageKey) -> bool {
        self.hung
            .lock()
            .expect("hung not poisoned")
            .contains(&key.to_string())
    }

    fn remember_hung(&self, key: &StorageKey) {
        let mut hung = self.hung.lock().expect("hung not poisoned");
        if hung.len() < MAX_HUNG_FAVICONS {
            hung.insert(key.to_string());
        }
    }

    pub(super) fn is_stalled(&self) -> bool {
        self.stalled_until
            .lock()
            .expect("stalled_until not poisoned")
            .is_some_and(|until| Instant::now() < until)
    }

    fn stall(&self) {
        *self
            .stalled_until
            .lock()
            .expect("stalled_until not poisoned") = Some(Instant::now() + self.stall_window);
    }

    /// Store raw bytes with the given extension.
    fn store_raw(&self, key: &StorageKey, data: &[u8], ext: &str) -> Option<StoredFavicon> {
        // Check if already cached.
        if self.storage.metadata(key, ext).is_some() {
            let path = self.storage.resolve(key, ext);
            return Some(StoredFavicon {
                key: key.to_string(),
                ext: ext.to_string(),
                path: path.to_string_lossy().into_owned(),
            });
        }

        match self.storage.store(key, data, ext) {
            Ok(()) => {
                let path = self.storage.resolve(key, ext);
                Some(StoredFavicon {
                    key: key.to_string(),
                    ext: ext.to_string(),
                    path: path.to_string_lossy().into_owned(),
                })
            }
            Err(e) => {
                log::warn!("write favicon {}.{}: {e:#}", &**key, ext);
                None
            }
        }
    }
}

/// Derive a file extension from a MIME content type.
fn ext_from_content_type(content_type: &str) -> String {
    match content_type {
        "image/svg+xml" => "svg".to_string(),
        "image/png" => "png".to_string(),
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico".to_string(),
        "image/jpeg" => "jpg".to_string(),
        "image/gif" => "gif".to_string(),
        "image/webp" => "webp".to_string(),
        _ => "bin".to_string(),
    }
}

// =========================================================
// Tests
// =========================================================

/// The share of the image pool a favicon's decode takes: its website, by
/// host, so one site whose icons hang the decoder holds one thread at most.
/// A URL without a host shares by the whole URL.
fn favicon_source(favicon_url: &str) -> DecodeSource {
    let host = url::Url::parse(favicon_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    DecodeSource::Website(host.unwrap_or_else(|| favicon_url.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use tempfile::TempDir;

    #[test]
    fn a_favicons_decode_takes_the_share_of_its_websites_host() {
        assert_eq!(
            favicon_source("https://example.com/favicon.ico"),
            DecodeSource::Website("example.com".to_owned())
        );
        assert_eq!(
            favicon_source("not a url"),
            DecodeSource::Website("not a url".to_owned())
        );
    }

    fn website(host: &str) -> Option<DecodeSource> {
        Some(DecodeSource::Website(host.to_owned()))
    }

    #[test]
    fn a_stored_favicon_names_its_website_by_its_key() {
        let tmp = TempDir::new().expect("create temp dir");
        let store = store(&tmp);
        for url in [
            "https://cdn.example.com/a.svg",
            "https://cdn.example.com/b.svg",
        ] {
            let stored = store
                .store(url, SVG_BYTES, "image/svg+xml")
                .stored()
                .expect("an SVG is stored");
            assert_eq!(
                store.website_of(&stored.key),
                website("cdn.example.com"),
                "{url}"
            );
        }
        let unknown = StorageKey::new("https://other.example/i.svg").to_string();
        assert_eq!(store.website_of(&unknown), None);
    }

    #[test]
    fn a_learned_website_is_forgotten_with_its_favicon_file() {
        let tmp = TempDir::new().expect("create temp dir");
        let store = store(&tmp);
        let (kept, dropped) = ("a".repeat(64), "b".repeat(64));
        store.learn_website(&kept, "https://kept.example/i.png");
        store.learn_website(&dropped, "https://dropped.example/i.png");

        store.cleanup(std::slice::from_ref(&kept));
        assert_eq!(store.website_of(&kept), website("kept.example"));
        assert_eq!(store.website_of(&dropped), None);

        store.clear();
        assert_eq!(store.website_of(&kept), None);
    }

    #[test]
    fn past_the_cap_no_further_website_is_learned() {
        let tmp = TempDir::new().expect("create temp dir");
        let store = store(&tmp);
        for index in 0..MAX_KNOWN_WEBSITES {
            store.learn_website(&format!("{index:064x}"), "https://a.example/i.png");
        }

        store.learn_website("late", "https://b.example/i.png");
        assert_eq!(store.website_of("late"), None);
        // A favicon the store knows may still change its website.
        let first = format!("{:064x}", 0);
        store.learn_website(&first, "https://c.example/i.png");
        assert_eq!(store.website_of(&first), website("c.example"));
    }

    /// Build a tiny solid-colour PNG at runtime via the `image` crate.
    /// We don't use a hand-rolled byte literal because the WebP encoder
    /// path requires a `DynamicImage` that survives `resize` and
    /// `write_to(WebP)` — easiest to start from a real image rather
    /// than a hand-crafted minimal stream.
    fn make_png_bytes() -> Vec<u8> {
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([255, 0, 0, 255]));
        let mut bytes: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)
            .expect("encode test PNG");
        bytes
    }

    const SVG_BYTES: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/>";

    fn store(tmp: &TempDir) -> FaviconStore {
        FaviconStore::new(tmp.path().to_path_buf())
    }

    #[test]
    fn store_converts_png_to_webp() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let stored = s
            .store(
                "https://example.test/icon.png",
                &make_png_bytes(),
                "image/png",
            )
            .stored()
            .expect("png stored");
        assert_eq!(stored.ext, "webp");
        // The on-disk file exists at the resolved path.
        assert!(std::path::Path::new(&stored.path).exists());
    }

    #[test]
    fn store_keeps_svg_as_is_when_decode_fails() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let stored = s
            .store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml")
            .stored()
            .expect("svg stored");
        assert_eq!(stored.ext, "svg");
        assert!(std::path::Path::new(&stored.path).exists());
    }

    #[test]
    fn store_uses_extension_from_unknown_content_type() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        // Bytes that the image crate cannot decode and that aren't SVG.
        let blob = b"not an image at all";
        let stored = s
            .store("https://example.test/x", blob, "application/octet-stream")
            .stored()
            .expect("raw stored");
        assert_eq!(stored.ext, "bin");
    }

    #[test]
    fn store_is_idempotent_for_same_url() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let first = s
            .store("https://example.test/i.png", &make_png_bytes(), "image/png")
            .stored()
            .expect("first store");
        let second = s
            .store("https://example.test/i.png", &make_png_bytes(), "image/png")
            .stored()
            .expect("second store");
        assert_eq!(first.key, second.key);
        assert_eq!(first.path, second.path);
    }

    #[test]
    fn resolve_returns_path_for_stored_favicon() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let stored = s
            .store("https://example.test/i.png", &make_png_bytes(), "image/png")
            .stored()
            .expect("stored");
        let resolved = s.resolve(&stored.key, &stored.ext).expect("resolved");
        assert_eq!(resolved, stored.path);
    }

    #[test]
    fn resolve_returns_none_for_missing_favicon() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        // Valid 64-char hex but never stored.
        let key = "0".repeat(64);
        assert!(s.resolve(&key, "webp").is_none());
    }

    // `resolve` takes its key and extension from icon URLs a gadget wrote,
    // so every text a gadget can send must end in `None`, not in a panic
    // or a path outside the cache.

    #[test]
    fn resolve_refuses_keys_that_are_too_short_to_shard() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        for key in ["", "a", "\u{e9}", "a\u{e9}"] {
            assert_eq!(s.resolve(key, "png"), None, "{key:?}");
        }
    }

    #[test]
    fn resolve_does_not_leave_the_cache_directory() {
        let tmp = TempDir::new().expect("temp dir");
        let cache = tmp.path().join("a/b/favicons");
        // `..` walks up only through folders that exist.
        std::fs::create_dir_all(&cache).expect("mkdir the cache");
        let s = FaviconStore::new(cache);
        let outside = tmp.path().join("real.png");
        std::fs::write(&outside, "image").expect("plant a file outside the cache");
        let absolute = tmp.path().join("real");
        let absolute = absolute.to_str().expect("utf-8 path");

        // Joined to the cache, the relative key reaches `real.png`.
        assert_eq!(s.resolve("../../real", "png"), None);
        // An absolute key replaces the base directory on `join`.
        assert_eq!(s.resolve(absolute, "png"), None);
    }

    #[test]
    fn resolve_refuses_a_key_that_is_no_lowercase_hash() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let key = StorageKey::new("https://example.test/icon.png");
        let hex: &str = &key;
        let upper = hex.to_uppercase();
        let shard = tmp.path().join(&upper[..2]);
        std::fs::create_dir_all(&shard).expect("mkdir");
        std::fs::write(shard.join(format!("{upper}.png")), "image").expect("plant");

        assert_eq!(s.resolve(&upper, "png"), None);
        assert_eq!(s.resolve(&hex[..63], "png"), None);
    }

    #[test]
    fn resolve_refuses_an_extension_the_store_never_writes() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let key = StorageKey::new("https://example.test/icon.png");
        let hex: &str = &key;
        let shard = tmp.path().join(&hex[..2]);
        std::fs::create_dir_all(&shard).expect("mkdir");
        for extension in ["exe", "png.exe", "", "WEBP"] {
            std::fs::write(shard.join(format!("{hex}.{extension}")), "x").expect("plant");
            assert_eq!(s.resolve(hex, extension), None, "{extension:?}");
        }
    }

    #[test]
    fn every_extension_the_store_writes_is_one_resolve_accepts() {
        let written = [
            WEBP_EXT.to_string(),
            ext_from_content_type("image/svg+xml"),
            ext_from_content_type("image/png"),
            ext_from_content_type("image/x-icon"),
            ext_from_content_type("image/vnd.microsoft.icon"),
            ext_from_content_type("image/jpeg"),
            ext_from_content_type("image/gif"),
            ext_from_content_type("image/webp"),
            ext_from_content_type("text/html"),
        ];
        for extension in written {
            assert!(
                HOST_FAVICON_EXTENSIONS.contains(&extension.as_str()),
                "{extension}"
            );
        }
    }

    #[test]
    fn cleanup_removes_files_not_in_valid_set() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let keep = s
            .store(
                "https://example.test/keep.png",
                &make_png_bytes(),
                "image/png",
            )
            .stored()
            .expect("keep stored");
        let drop = s
            .store("https://example.test/drop.svg", SVG_BYTES, "image/svg+xml")
            .stored()
            .expect("drop stored");

        s.cleanup(std::slice::from_ref(&keep.key));

        assert!(s.resolve(&keep.key, &keep.ext).is_some());
        assert!(s.resolve(&drop.key, &drop.ext).is_none());
    }

    #[test]
    fn disk_usage_reflects_total_bytes() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        assert_eq!(s.disk_usage(), 0);
        s.store("https://example.test/a.png", &make_png_bytes(), "image/png")
            .stored()
            .expect("stored");
        s.store("https://example.test/b.svg", SVG_BYTES, "image/svg+xml")
            .stored()
            .expect("stored");
        assert!(s.disk_usage() > 0);
    }

    #[test]
    fn clear_empties_directory() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store(&tmp);
        let stored = s
            .store("https://example.test/a.png", &make_png_bytes(), "image/png")
            .stored()
            .expect("stored");
        assert!(s.resolve(&stored.key, &stored.ext).is_some());

        s.clear();
        assert!(s.resolve(&stored.key, &stored.ext).is_none());
        assert_eq!(s.disk_usage(), 0);
    }

    // =========================================================
    // ext_from_content_type — pure mapping, exhaustively covered.
    // =========================================================

    #[test]
    fn ext_from_content_type_known_types() {
        assert_eq!(ext_from_content_type("image/svg+xml"), "svg");
        assert_eq!(ext_from_content_type("image/png"), "png");
        assert_eq!(ext_from_content_type("image/x-icon"), "ico");
        assert_eq!(ext_from_content_type("image/vnd.microsoft.icon"), "ico");
        assert_eq!(ext_from_content_type("image/jpeg"), "jpg");
        assert_eq!(ext_from_content_type("image/gif"), "gif");
        assert_eq!(ext_from_content_type("image/webp"), "webp");
    }

    #[test]
    fn ext_from_content_type_unknown_falls_back_to_bin() {
        assert_eq!(ext_from_content_type("image/heic"), "bin");
        assert_eq!(ext_from_content_type("application/json"), "bin");
        assert_eq!(ext_from_content_type(""), "bin");
    }

    /// A store holding one favicon in a directory that cannot be
    /// changed, so removing the file fails.
    #[cfg(unix)]
    fn store_with_undeletable_favicon(
        tmp: &TempDir,
    ) -> (FaviconStore, crate::test_support::ReadOnlyDir) {
        let s = store(tmp);
        let stored = s
            .store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml")
            .stored()
            .expect("svg stored");
        let shard = std::path::Path::new(&stored.path)
            .parent()
            .expect("shard directory")
            .to_owned();
        (s, crate::test_support::ReadOnlyDir::new(shard))
    }

    #[cfg(unix)]
    #[test]
    fn a_cleanup_that_cannot_delete_a_file_logs_the_cause_at_debug() {
        let tmp = TempDir::new().expect("temp dir");
        let (s, _locked) = store_with_undeletable_favicon(&tmp);

        let records = crate::log_capture::capture(|| s.cleanup(&[]));

        let debug: Vec<_> = records
            .iter()
            .filter(|record| record.level == log::Level::Debug)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(debug.len(), 1, "{records:?}");
        assert!(
            debug[0].starts_with("website metadata: remove an orphaned favicon: delete "),
            "{}",
            debug[0]
        );
    }

    #[cfg(unix)]
    #[test]
    fn clearing_the_favicons_logs_a_file_that_cannot_be_deleted_at_debug() {
        let tmp = TempDir::new().expect("temp dir");
        let (s, _locked) = store_with_undeletable_favicon(&tmp);

        let records = crate::log_capture::capture(|| s.clear());

        let debug: Vec<_> = records
            .iter()
            .filter(|record| record.level == log::Level::Debug)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(debug.len(), 1, "{records:?}");
        assert!(
            debug[0].starts_with("website metadata: remove a cached favicon: delete "),
            "{}",
            debug[0]
        );
    }

    // ---------------------------------------------------------
    // The image pool
    // ---------------------------------------------------------

    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};

    use crate::runtime::MAX_PENDING;

    /// The longest a held pool job waits when nobody opens its gate.
    const GATE_LIMIT: Duration = Duration::from_secs(30);

    /// A pool of the test's own that counts a job as hanging as soon as it
    /// runs.
    fn private_pool() -> &'static ImagePool {
        Box::leak(Box::new(ImagePool::new(2).with_start_grace(Duration::ZERO)))
    }

    /// A store that decodes on `pool` with `decoder`, waits up to thirty
    /// seconds for a decode and keeps a stall for `stall_window`.
    fn store_on(
        tmp: &TempDir,
        pool: &'static ImagePool,
        stall_window: Duration,
        decoder: Decoder,
    ) -> FaviconStore {
        FaviconStore::with_decode_pool(
            tmp.path().to_path_buf(),
            pool,
            Duration::from_secs(30),
            stall_window,
        )
        .with_decoder(decoder)
    }

    fn real_decoder() -> Decoder {
        Arc::new(decode_to_webp)
    }

    /// A decoder that counts its calls and answers `None`.
    fn counting_decoder(calls: &Arc<AtomicUsize>) -> Decoder {
        let calls = Arc::clone(calls);
        Arc::new(move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            None
        })
    }

    /// A job that holds a pool thread until its gate is dropped.
    fn held(gate: Receiver<()>) -> impl FnOnce() + Send + 'static {
        move || {
            crate::best_effort::discard(gate.recv_timeout(GATE_LIMIT), "an opened or dropped gate");
        }
    }

    #[test]
    fn an_svg_is_stored_even_while_the_pool_is_stalled() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store_on(
            &tmp,
            private_pool(),
            Duration::from_secs(3600),
            real_decoder(),
        );
        s.stall();

        let outcome = s.store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml");

        let stored = outcome.stored().expect("the svg is stored");
        assert_eq!(stored.ext, "svg");
    }

    #[test]
    fn bytes_of_no_raster_format_never_reach_the_pool() {
        let tmp = TempDir::new().expect("temp dir");
        let calls = Arc::new(AtomicUsize::new(0));
        let s = store_on(
            &tmp,
            private_pool(),
            Duration::ZERO,
            counting_decoder(&calls),
        );

        s.store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml");

        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_favicon_beyond_the_size_limit_is_kept_raw_and_not_decoded() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store_on(&tmp, private_pool(), Duration::ZERO, real_decoder());
        let image = image::RgbaImage::from_pixel(2000, 1, image::Rgba([1, 2, 3, 255]));
        let mut wide = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut wide), image::ImageFormat::Png)
            .expect("encode a wide png");

        let stored = s
            .store("https://example.test/wide.png", &wide, "image/png")
            .stored()
            .expect("the bytes are stored raw");

        assert_eq!(stored.ext, "png", "a decode would have made it webp");
    }

    #[test]
    fn a_stalled_store_answers_a_second_url_without_the_pool() {
        let tmp = TempDir::new().expect("temp dir");
        let calls = Arc::new(AtomicUsize::new(0));
        let s = store_on(
            &tmp,
            private_pool(),
            Duration::from_secs(3600),
            counting_decoder(&calls),
        );
        s.stall();

        let outcome = s.store("https://example.test/b.png", &make_png_bytes(), "image/png");

        assert!(matches!(outcome, StoreOutcome::Unavailable));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_refused_job_is_unavailable_and_stalls_the_store() {
        let tmp = TempDir::new().expect("temp dir");
        let pool = private_pool();
        let mut gates = Vec::new();
        let mut jobs = Vec::new();
        for _ in 0..MAX_PENDING {
            let (gate, at) = channel();
            gates.push(gate);
            jobs.push(pool.spawn(held(at)).expect("the pool has room"));
        }
        let s = store_on(&tmp, pool, Duration::from_secs(3600), real_decoder());

        let outcome = s.store("https://example.test/a.png", &make_png_bytes(), "image/png");

        assert!(matches!(outcome, StoreOutcome::Unavailable));
        assert!(s.is_stalled());
        drop(gates);
        drop(jobs);
    }

    #[test]
    fn a_decoder_that_panics_leaves_the_bytes_stored_raw() {
        let tmp = TempDir::new().expect("temp dir");
        let s = store_on(
            &tmp,
            private_pool(),
            Duration::ZERO,
            Arc::new(|_, _| panic!("the decoder fails on these bytes")),
        );

        let stored = s
            .store("https://example.test/a.png", &make_png_bytes(), "image/png")
            .stored()
            .expect("the bytes are stored raw");

        assert_eq!(stored.ext, "png");
        assert!(std::path::Path::new(&stored.path).exists());
        assert!(!s.is_stalled(), "bytes that fail do not stall the pool");
    }

    #[test]
    fn a_decode_that_hangs_is_not_attempted_again() {
        let tmp = TempDir::new().expect("temp dir");
        let calls = Arc::new(AtomicUsize::new(0));
        let (gate, at) = channel::<()>();
        let at = std::sync::Mutex::new(at);
        let (entered, entered_at) = channel::<()>();
        let entered = std::sync::Mutex::new(entered);
        let entered_at = std::sync::Mutex::new(entered_at);
        let counted = Arc::clone(&calls);
        let s = store_on(
            &tmp,
            private_pool(),
            Duration::ZERO,
            Arc::new(move |_, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                crate::best_effort::discard(
                    entered.lock().expect("no panic holds it").send(()),
                    "the test may be over",
                );
                crate::best_effort::discard(
                    at.lock()
                        .expect("no panic holds it")
                        .recv_timeout(GATE_LIMIT),
                    "an opened or dropped gate",
                );
                None
            }),
        )
        // The wait ends when the decoder has started, not by a clock.
        .with_waiter(Arc::new(move |_, _| {
            entered_at
                .lock()
                .expect("no panic holds it")
                .recv_timeout(GATE_LIMIT)
                .expect("the decoder starts");
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        }));
        let url = "https://example.test/hang.png";

        let first = s.store(url, &make_png_bytes(), "image/png");
        let second = s.store(url, &make_png_bytes(), "image/png");

        assert!(matches!(first, StoreOutcome::Hung), "the bytes hang");
        assert!(matches!(second, StoreOutcome::Hung));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "submitted once");
        drop(gate);
    }

    #[test]
    fn a_decode_that_never_left_the_queue_is_attempted_again_later() {
        let tmp = TempDir::new().expect("temp dir");
        let pool = private_pool();
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let jobs = [
            pool.spawn(held(first_at)).expect("room"),
            pool.spawn(held(second_at)).expect("room"),
        ];
        let calls = Arc::new(AtomicUsize::new(0));
        let waits = Arc::new(AtomicUsize::new(0));
        let counted_waits = Arc::clone(&waits);
        let s = store_on(&tmp, pool, Duration::ZERO, counting_decoder(&calls)).with_waiter(
            Arc::new(move |receiver, _| {
                // The first wait gives up at once, while the job is queued
                // behind the two held ones; later waits are real.
                if counted_waits.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                } else {
                    receiver.recv_timeout(GATE_LIMIT)
                }
            }),
        );

        let queued = s.store("https://example.test/q.png", &make_png_bytes(), "image/png");
        drop((first, second));
        drop(jobs);
        let retried = s.store("https://example.test/q.png", &make_png_bytes(), "image/png");

        assert!(matches!(queued, StoreOutcome::Unavailable));
        assert!(
            matches!(retried, StoreOutcome::Stored(_)),
            "the retry reached the decoder"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
