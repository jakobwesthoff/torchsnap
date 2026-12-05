// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// File-Based Blob Storage
//
// Generic sharded file storage for binary data. Files are
// stored in a two-level directory hierarchy to avoid large
// flat directories:
//
//   base_dir/<2-hex-prefix>/<full-hash>.<ext>
//
// The `StorageKey` newtype wraps a blake3 hex hash, ensuring
// callers cannot accidentally pass raw strings where a hashed
// key is expected. The `FileStorage` struct handles all I/O
// — creating shard directories, reading, writing, deleting,
// and iterating stored entries.
// =========================================================

use std::fs;
use std::ops::Deref;
use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::{Context, Result};

// =========================================================
// StorageKey
// =========================================================

/// Typesafe storage key — a blake3 hex hash of arbitrary input.
///
/// Constructed via `StorageKey::new(input)`, which hashes the
/// input into a 64-character lowercase hex string. Can be
/// dereferenced to `&str` for comparisons and display.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StorageKey(String);

impl StorageKey {
    /// Hash an arbitrary input string to produce a storage key.
    pub fn new(input: &str) -> Self {
        Self(blake3::hash(input.as_bytes()).to_hex().to_string())
    }

    /// A key from text that did not come from [`StorageKey::new`]: a
    /// file name on disk or a value a gadget sent. `None` unless the text
    /// is a 64-character lowercase hex blake3 hash, the one shape
    /// [`FileStorage::resolve`] can turn into a path inside its directory.
    pub fn parse(text: &str) -> Option<Self> {
        let is_hash =
            text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        is_hash.then(|| Self(text.to_string()))
    }

    /// Reconstruct a key from a raw hex string read from the
    /// application's own database. The caller is responsible for ensuring
    /// the hex string is a valid blake3 hash; text from anywhere else
    /// goes through [`StorageKey::parse`].
    pub(crate) fn from_raw(hex: String) -> Self {
        Self(hex)
    }
}

impl Deref for StorageKey {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

// =========================================================
// EntryMetadata
// =========================================================

/// Filesystem metadata for a stored entry.
pub struct EntryMetadata {
    pub modified: SystemTime,
    /// Not currently read by any consumer, but essentially free to
    /// collect alongside `modified` and useful for future diagnostics
    /// or cache-eviction strategies.
    #[allow(dead_code)]
    pub size: u64,
}

// =========================================================
// FileStorage
// =========================================================

/// Sharded file storage for binary blobs.
///
/// Directory layout:
/// ```text
/// base_dir/
///   <first-2-hex-chars>/
///     <full-64-char-hash>.<ext>
/// ```
#[derive(Clone)]
pub struct FileStorage {
    base_dir: PathBuf,
}

impl FileStorage {
    pub fn new(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    /// The directory the storage keeps its entries in.
    pub fn base_dir(&self) -> &std::path::Path {
        &self.base_dir
    }

    /// Create a sub-storage rooted at `base_dir/<subdir>`.
    ///
    /// Useful for scoping storage per gadget or per content type
    /// without creating a whole new directory tree.
    #[must_use]
    pub fn scoped(&self, subdir: &str) -> Self {
        Self {
            base_dir: self.base_dir.join(subdir),
        }
    }

    /// Absolute path where an entry with the given key and
    /// extension would be stored.
    pub fn resolve(&self, key: &StorageKey, ext: &str) -> PathBuf {
        let hex: &str = key;
        self.base_dir.join(&hex[..2]).join(format!("{hex}.{ext}"))
    }

    /// Write `data` to the storage location for `key` with
    /// the given file extension, creating shard directories
    /// as needed.
    pub fn store(&self, key: &StorageKey, data: &[u8], ext: &str) -> Result<()> {
        let path = self.resolve(key, ext);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("create storage shard directory")?;
        }
        fs::write(&path, data).with_context(|| format!("write {}", path.display()))
    }

    /// Read the stored data for `key`, returning `Ok(None)` if
    /// no file exists at the expected path.
    pub fn load(&self, key: &StorageKey, ext: &str) -> Result<Option<Vec<u8>>> {
        let path = self.resolve(key, ext);
        match fs::read(&path) {
            Ok(data) => Ok(Some(data)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    /// Delete the stored file for `key`. No-op if the file
    /// does not exist.
    pub fn delete(&self, key: &StorageKey, ext: &str) -> Result<()> {
        let path = self.resolve(key, ext);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("delete {}", path.display())),
        }
    }

    /// Return filesystem metadata for a stored entry, or `None`
    /// if the file does not exist.
    pub fn metadata(&self, key: &StorageKey, ext: &str) -> Option<EntryMetadata> {
        let meta = fs::metadata(self.resolve(key, ext)).ok()?;
        Some(EntryMetadata {
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            size: meta.len(),
        })
    }

    /// Iterate all stored entries, yielding `(key, extension, metadata)`
    /// for each file found in the shard directories.
    ///
    /// Silently skips files whose names cannot be parsed as valid
    /// entries (e.g. no extension, non-UTF-8 names, a stem that is no
    /// storage key).
    pub fn entries(&self) -> impl Iterator<Item = (StorageKey, String, EntryMetadata)> {
        let shard_dirs = fs::read_dir(&self.base_dir).into_iter().flatten().flatten();

        shard_dirs.flat_map(|shard_entry| {
            let shard_path = shard_entry.path();
            if !shard_path.is_dir() {
                return Vec::new();
            }

            let files = match fs::read_dir(&shard_path) {
                Ok(f) => f,
                Err(_) => return Vec::new(),
            };

            files
                .flatten()
                .filter_map(|file_entry| {
                    let path = file_entry.path();
                    let stem = path.file_stem()?.to_str()?;
                    let ext = path.extension()?.to_str()?.to_string();
                    // `resolve` turns a key into a path by slicing its
                    // first characters, so only real keys come back.
                    let key = StorageKey::parse(stem)?;
                    let meta = fs::metadata(&path).ok()?;

                    Some((
                        key,
                        ext,
                        EntryMetadata {
                            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                            size: meta.len(),
                        },
                    ))
                })
                .collect::<Vec<_>>()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_exactly_a_lowercase_hex_blake3_hash() {
        let key = StorageKey::new("https://example.test/icon.png");
        let hex: &str = &key;
        assert_eq!(StorageKey::parse(hex), Some(key.clone()));

        let upper = hex.to_uppercase();
        let mixed = format!("A{}", &hex[1..]);
        for text in [
            "",
            "a",
            "aé",
            "../x",
            "/etc/x",
            &hex[..63],
            &format!("{hex}0"),
            &upper,
            &mixed,
            &format!("{}g", &hex[..63]),
        ] {
            assert_eq!(StorageKey::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn entries_skips_files_whose_name_is_no_storage_key() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let storage = FileStorage::new(tmp.path().to_path_buf());
        let key = StorageKey::new("kept");
        storage.store(&key, b"data", "bin").expect("stored");
        // `resolve` slices the first two characters of a key, so a stray
        // one-character stem must never come back as a key.
        let shard = tmp.path().join("ab");
        std::fs::create_dir_all(&shard).expect("mkdir");
        for stray in ["a.png", "notes.txt", "é.png"] {
            std::fs::write(shard.join(stray), "x").expect("write stray");
        }

        let found: Vec<_> = storage
            .entries()
            .map(|(key, ext, _)| (key.to_string(), ext))
            .collect();

        assert_eq!(found, vec![(key.to_string(), "bin".to_string())]);
    }
}
