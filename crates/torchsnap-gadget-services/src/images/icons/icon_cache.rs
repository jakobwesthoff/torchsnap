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
//   - An optional source mtime for staleness checks
//   - A lazy closure that produces a `DynamicImage` on cache miss
//
// File I/O is delegated to `FileStorage` from the storage
// module. The icon-specific logic (WebP encoding, per-gadget
// subdirectories, mtime-based invalidation) stays here.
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
// Source mtime
// =========================================================

/// The modification time of the file an icon comes from, for
/// `IconCache::ensure_icon`. A source whose time cannot be read gives
/// `None`, which counts any cached icon as current, so the cause is
/// logged: it is the only trace of an icon that never refreshes.
pub fn source_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .inspect_err(|error| {
            log::debug!(
                "read the modification time of {}: {error}; a cached icon counts as current",
                path.display()
            );
        })
        .ok()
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

    /// The directory every cached icon lies below. Only the host writes
    /// there.
    pub fn root(&self) -> &std::path::Path {
        self.storage.base_dir()
    }

    /// Return the valid cached icon, processing
    /// and storing the result of `image_fn` on cache miss.
    ///
    /// - `gadget_id` scopes the cache subdirectory.
    /// - `key` is a blake3-hashed `StorageKey`.
    /// - `source_mtime` controls staleness: `Some(t)` means the
    ///   cached icon must be at least as new as `t`; `None` means
    ///   any existing cached file is valid (for immutable sources
    ///   like SF Symbols).
    /// - `image_fn` is called lazily only on cache miss. It should
    ///   return `Ok(Some(img))` on success, `Ok(None)` if no icon
    ///   is available, or `Err` on failure.
    pub fn ensure_icon(
        &self,
        gadget_id: &GadgetId,
        key: &StorageKey,
        source_mtime: Option<SystemTime>,
        image_fn: impl FnOnce() -> anyhow::Result<Option<DynamicImage>>,
    ) -> Option<CachedIcon> {
        let gadget_storage = self.storage.scoped(gadget_id.as_str());

        if self.is_cache_valid(&gadget_storage, key, source_mtime) {
            return Some(CachedIcon(gadget_storage.resolve(key, ICON_EXT)));
        }

        // Cache miss or stale — call the image provider, then
        // resize and encode to WebP via the shared processor.
        match image_fn() {
            Ok(Some(image)) => {
                let webp_bytes = match icon_processing::process_icon(image) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        log::warn!("process icon for cache key {}: {e:#}", &**key);
                        return None;
                    }
                };

                match gadget_storage.store(key, &webp_bytes, ICON_EXT) {
                    Ok(()) => Some(CachedIcon(gadget_storage.resolve(key, ICON_EXT))),
                    Err(e) => {
                        log::warn!("write icon cache: {e:#}");
                        None
                    }
                }
            }
            Ok(None) => None,
            Err(e) => {
                log::warn!("extract icon for cache key {}: {e:#}", &**key);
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
                log::debug!("icon cache: remove an unused icon of {gadget_id}: {error:#}");
            }
        }
    }

    /// Check whether a cached icon file is still valid.
    ///
    /// When `source_mtime` is `None`, any existing file is valid
    /// (for immutable sources like system-provided symbols).
    /// When `Some(t)`, the cached icon must have an mtime >= t.
    fn is_cache_valid(
        &self,
        storage: &FileStorage,
        key: &StorageKey,
        source_mtime: Option<SystemTime>,
    ) -> bool {
        let entry_meta = match storage.metadata(key, ICON_EXT) {
            Some(m) => m,
            None => return false,
        };

        match source_mtime {
            None => true,
            Some(source_time) => entry_meta.modified >= source_time,
        }
    }
}

#[cfg(all(test, unix))]
#[path = "icon_cache_tests.rs"]
mod tests;
