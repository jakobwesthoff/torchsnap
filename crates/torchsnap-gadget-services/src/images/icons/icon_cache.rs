// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Icon Cache
//
// Generic, multi-gadget disk cache for processed icon images.
// Each gadget scopes its icons under a separate subdirectory,
// and files are sharded by the first two hex characters of
// the cache key to avoid large flat directories.
//
// Callers provide:
//   - A gadget ID (directory scope)
//   - A typesafe `StorageKey` (blake3 hash of arbitrary input)
//   - An optional source change time for staleness checks
//   - A lazy closure that produces a `DynamicImage` on cache miss
//
// File I/O is delegated to `FileStorage` from the storage
// module. The icon-specific logic (WebP encoding, per-gadget
// subdirectories, time-based invalidation) stays here.
// =========================================================

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use image::DynamicImage;

use torchsnap_gadget_manifest::GadgetId;
use torchsnap_storage::{FileStorage, StorageKey};

use super::AppLookup;

use super::icon_processing;

/// Extension used for all cached icon files.
const ICON_EXT: &str = "webp";

// =========================================================
// Source change time
// =========================================================

/// When the file an icon comes from was last changed, for
/// `IconCache::ensure_icon`. A source whose time cannot be read gives
/// `None`, which counts any cached icon as current, so the cause is
/// logged: it is the only trace of an icon that never refreshes.
///
/// This is the change time, not the modification time. Copying, `ditto`
/// and unpacking keep the modification time of the build, so an update
/// built before its predecessor's icon was cached would keep that icon.
/// The system sets the change time itself at each install.
pub fn source_changed_at(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|metadata| changed_at(&metadata))
        .inspect_err(|error| {
            log::debug!(
                path:% = path.display(), reason:% = error; "Could not read the change time of {}, so a cached icon counts as current: {error}",
                path.display()
            );
        })
        .ok()
}

#[cfg(unix)]
fn changed_at(metadata: &std::fs::Metadata) -> std::io::Result<SystemTime> {
    use std::os::unix::fs::MetadataExt as _;

    // A time before 1970 reads as 1970, which any cached icon is newer than.
    let seconds = u64::try_from(metadata.ctime()).unwrap_or(0);
    let nanoseconds = u32::try_from(metadata.ctime_nsec()).unwrap_or(0);
    Ok(SystemTime::UNIX_EPOCH + std::time::Duration::new(seconds, nanoseconds))
}

/// Other systems have no application icons, and their metadata has no
/// change time.
#[cfg(not(unix))]
fn changed_at(metadata: &std::fs::Metadata) -> std::io::Result<SystemTime> {
    metadata.modified()
}

// =========================================================
// CachedIcon
// =========================================================

/// An icon file the cache wrote. Only the cache makes one, so whoever holds
/// it knows the host encoded the file and may decode it without the caution
/// a file a gadget names calls for.
///
/// ```compile_fail,E0423
/// use torchsnap_gadget_services::images::icons::CachedIcon;
///
/// // The field is private to the icon cache.
/// let forged = CachedIcon(std::path::PathBuf::from("/etc/passwd"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CachedIcon(PathBuf);

impl CachedIcon {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

// =========================================================
// IconCache
// =========================================================

/// Disk-based icon cache shared across gadgets.
///
/// Directory layout (managed by `FileStorage`):
/// ```text
/// base_dir/
///   <gadget_id>/
///     <first-2-hex>/
///       <full-hash>.webp
/// ```
pub struct IconCache {
    storage: FileStorage,
    app_lookup: Option<Arc<dyn AppLookup>>,
}

impl IconCache {
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            storage: FileStorage::new(base_dir),
            app_lookup: None,
        }
    }

    /// Lets gadgets with the `app-icons` permission have application
    /// identifiers resolved, through `lookup`.
    #[must_use]
    pub fn with_app_lookup(mut self, lookup: Arc<dyn AppLookup>) -> Self {
        self.app_lookup = Some(lookup);
        self
    }

    pub(super) fn app_lookup(&self) -> Option<&dyn AppLookup> {
        self.app_lookup.as_deref()
    }

    /// Return the valid cached icon, processing
    /// and storing the result of `image_fn` on cache miss.
    ///
    /// - `gadget_id` scopes the cache subdirectory.
    /// - `key` is a blake3-hashed `StorageKey`.
    /// - `source_changed_at` controls staleness: `Some(t)` means the
    ///   cached icon must be written at `t` or later; `None` means
    ///   any existing cached file is valid (for immutable sources
    ///   like SF Symbols).
    /// - `image_fn` is called lazily only on cache miss. It should
    ///   return `Ok(Some(img))` on success, `Ok(None)` if no icon
    ///   is available, or `Err` on failure.
    pub fn ensure_icon(
        &self,
        gadget_id: &GadgetId,
        key: &StorageKey,
        source_changed_at: Option<SystemTime>,
        image_fn: impl FnOnce() -> anyhow::Result<Option<DynamicImage>>,
    ) -> Option<CachedIcon> {
        let gadget_storage = self.storage.scoped(gadget_id.as_str());

        if self.is_cache_valid(&gadget_storage, key, source_changed_at) {
            return Some(CachedIcon(gadget_storage.resolve(key, ICON_EXT)));
        }

        // Cache miss or stale — call the image provider, then
        // resize and encode to WebP via the shared processor.
        match image_fn() {
            Ok(Some(image)) => {
                let webp_bytes = match icon_processing::process_icon(image) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        log::warn!(key = &**key, reason:% = format_args!("{e:#}"); "Could not process the icon for cache key {}: {e:#}", &**key);
                        return None;
                    }
                };

                match gadget_storage.store(key, &webp_bytes, ICON_EXT) {
                    Ok(()) => Some(CachedIcon(gadget_storage.resolve(key, ICON_EXT))),
                    Err(e) => {
                        log::warn!(key = &**key, reason:% = format_args!("{e:#}"); "Could not write the icon cache: {e:#}");
                        None
                    }
                }
            }
            Ok(None) => None,
            Err(e) => {
                log::warn!(key = &**key, reason:% = format_args!("{e:#}"); "Could not extract the icon for cache key {}: {e:#}", &**key);
                None
            }
        }
    }

    /// Remove cached icons not referenced by any active entry.
    ///
    /// Only touches the subtree for `gadget_id`. Walks all shard
    /// subdirectories and deletes files whose key is not in the
    /// valid set.
    pub fn cleanup(&self, gadget_id: &GadgetId, valid_keys: &HashSet<StorageKey>) {
        let gadget_storage = self.storage.scoped(gadget_id.as_str());

        // Collect valid hex strings for fast lookup.
        let valid_stems: HashSet<&str> = valid_keys.iter().map(|k| &**k).collect();

        for (key, ext, _meta) in gadget_storage.entries() {
            if !valid_stems.contains(&*key)
                && let Err(error) = gadget_storage.delete(&key, &ext)
            {
                // Best effort: an icon that stays is only a leftover file.
                log::debug!(gadget:% = gadget_id, reason:% = format_args!("{error:#}"); "Could not remove an unused icon from the cache: {error:#}");
            }
        }
    }

    /// Check whether a cached icon file is still valid.
    ///
    /// When `source_changed_at` is `None`, any existing file is valid
    /// (for immutable sources like system-provided symbols).
    /// When `Some(t)`, the cached icon's modification time must be `t` or
    /// later.
    fn is_cache_valid(
        &self,
        storage: &FileStorage,
        key: &StorageKey,
        source_changed_at: Option<SystemTime>,
    ) -> bool {
        let entry_meta = match storage.metadata(key, ICON_EXT) {
            Some(m) => m,
            None => return false,
        };

        match source_changed_at {
            None => true,
            Some(source_time) => entry_meta.modified >= source_time,
        }
    }
}

#[cfg(all(test, unix))]
#[path = "icon_cache_tests.rs"]
mod tests;
