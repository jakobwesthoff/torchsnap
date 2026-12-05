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

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::ImageReader;

use super::favicon_url::HOST_FAVICON_EXTENSIONS;
use crate::icons;
use crate::runtime::{ImageDecodeError, ImagePool};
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
    #[cfg(test)]
    pub fn stored(self) -> Option<StoredFavicon> {
        match self {
            Self::Stored(stored) => Some(stored),
            Self::Unstorable | Self::Unavailable => None,
        }
    }
}

/// What the decode step of [`FaviconStore::store`] made of the bytes.
enum Decoded {
    Stored(StoredFavicon),
    /// The decoder does not take the bytes, as for an SVG.
    NotRaster,
    Unavailable,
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
}

/// What [`FaviconStore::store`] made of a favicon.
pub enum StoreOutcome {
    /// The favicon is on disk.
    Stored(StoredFavicon),
    /// The bytes could not be stored. Asking again gives the same answer.
    Unstorable,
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
        }
    }

    /// Store a favicon image, converting rasters to WebP where possible.
    ///
    /// Returns the storage key, extension, and path on success. The
    /// caller should persist `key` and `ext` in the metadata DB so
    /// `resolve()` can find the file later without probing.
    pub fn store(&self, favicon_url: &str, image_bytes: &[u8], content_type: &str) -> StoreOutcome {
        let key = StorageKey::new(favicon_url);

        // Try to decode as a raster image and convert to WebP for
        // consistent sizing and format across all cached favicons.
        match self.try_store_as_webp(&key, image_bytes) {
            Decoded::Stored(stored) => return StoreOutcome::Stored(stored),
            Decoded::Unavailable => return StoreOutcome::Unavailable,
            Decoded::NotRaster => {}
        }

        // Raster decode failed — store the raw bytes with an
        // extension derived from the content type.
        let ext = ext_from_content_type(content_type);
        self.store_raw(&key, image_bytes, &ext)
            .map_or(StoreOutcome::Unstorable, StoreOutcome::Stored)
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

        for (key, ext, _meta) in self.storage.entries() {
            if !valid_set.contains(&*key)
                && let Err(error) = self.storage.delete(&key, &ext)
            {
                log::debug!("website metadata: remove an orphaned favicon: {error:#}");
            }
        }
    }

    /// Remove all stored favicon files.
    pub fn clear(&self) {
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
    /// as WebP. Returns `None` if decoding fails (e.g. SVG input).
    fn try_store_as_webp(&self, key: &StorageKey, image_bytes: &[u8]) -> Decoded {
        // Check if already cached.
        if self.storage.metadata(key, WEBP_EXT).is_some() {
            let path = self.storage.resolve(key, WEBP_EXT);
            return Decoded::Stored(StoredFavicon {
                key: key.to_string(),
                ext: WEBP_EXT.to_string(),
                path: path.to_string_lossy().into_owned(),
            });
        }

        if self.is_stalled() {
            return Decoded::Unavailable;
        }

        let bytes = image_bytes.to_vec();
        let webp = self.pool.run_blocking(
            move || {
                let reader = ImageReader::new(Cursor::new(bytes))
                    .with_guessed_format()
                    .ok()?;
                let img = reader.decode().ok()?;
                icons::process_icon(img).ok()
            },
            self.decode_timeout,
        );
        let webp_bytes = match webp {
            Ok(Some(webp_bytes)) => webp_bytes,
            Ok(None) => return Decoded::NotRaster,
            Err(ImageDecodeError::TimedOut) => {
                self.stall();
                log::warn!("website metadata: decoding a favicon took too long");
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

    fn is_stalled(&self) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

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
}
