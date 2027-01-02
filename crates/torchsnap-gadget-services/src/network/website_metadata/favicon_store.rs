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

use super::favicon_ref::HOST_FAVICON_EXTENSIONS;
use crate::images::icons;
use crate::images::image_pool::{DecodeSource, ImageDecodeError, ImagePool};
use torchsnap_storage::{FileStorage, StorageKey};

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
            &crate::images::image_pool::JobProbe,
        ) -> Result<Option<Vec<u8>>, std::sync::mpsc::RecvTimeoutError>
        + Send
        + Sync,
>;

type Decoder = std::sync::Arc<dyn Fn(&[u8], image::ImageFormat) -> Option<Vec<u8>> + Send + Sync>;

/// The widest and tallest favicon that is decoded, and the most memory a
/// decode may allocate. The launcher refuses an icon beyond 1024 pixels
/// the same way.
const MAX_FAVICON_SIDE: u32 = 1024;
const MAX_FAVICON_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

/// How many favicons that hung a decoder are remembered. At the cap a
/// further hang is not remembered, which is intended: each hang holds an
/// image pool thread for good and the pool replaces only a few (ADR 95),
/// so decoding stops long before the cap, which bounds the memory of a
/// flood of them.
const MAX_HUNG_FAVICONS: usize = 1024;

/// How many favicons' websites the store keeps. Past it a favicon's
/// website is not learned and the launcher decodes the favicon in a share
/// of its own, which bounds the memory a flood of lookups can take.
const MAX_KNOWN_WEBSITES: usize = 4096;

fn decode_to_webp(bytes: &[u8], format: image::ImageFormat) -> Option<Vec<u8>> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_FAVICON_SIDE);
    limits.max_image_height = Some(MAX_FAVICON_SIDE);
    limits.max_alloc = Some(MAX_FAVICON_ALLOC_BYTES);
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
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_waiter(mut self, waiter: Waiter) -> Self {
        self.waiter = Some(waiter);
        self
    }

    /// The same store with `decoder` in place of the real one.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_decoder(mut self, decoder: Decoder) -> Self {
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
    /// Called by the retention cleanup after evicting expired metadata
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
                log::debug!(reason:% = format_args!("{error:#}"); "Could not remove an orphaned favicon: {error:#}");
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
                log::debug!(reason:% = format_args!("{error:#}"); "Could not remove a cached favicon: {error:#}");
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
        // Named one by one: the crate also has decoders for gadgets'
        // pictures, which no favicon is decoded with.
        let format = match image::guess_format(image_bytes) {
            Ok(
                format @ (image::ImageFormat::Png
                | image::ImageFormat::Ico
                | image::ImageFormat::WebP
                | image::ImageFormat::Jpeg
                | image::ImageFormat::Gif),
            ) => format,
            _ => return Decoded::NotRaster,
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
                log::warn!("Could not store a favicon: it hangs the decoder");
                return Decoded::Hung;
            }
            Err(ImageDecodeError::TimedOut { hung: false }) => {
                self.stall();
                log::warn!("Could not store a favicon: it waited too long for the image pool");
                return Decoded::Unavailable;
            }
            Err(ImageDecodeError::Refused) => {
                self.stall();
                log::warn!("Could not store a favicon: the image pool is full");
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
                log::warn!(key = &**key, reason:% = format_args!("{e:#}"); "Could not write the favicon {}.{}: {e:#}", &**key, ext);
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
#[path = "favicon_store_tests.rs"]
mod tests;
