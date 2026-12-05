// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot set behind one interface: the shipped pack `mascots.pack`
//! (ADR 0081) or a plain directory such as `assets/mascot/`.
//!
//! A pack is a zip whose entries are stored uncompressed. It is mapped
//! into memory and every entry is a slice of that map, so showing one
//! image faults in the pages of that image only and nothing is copied.
//! A directory serves debug builds and tests, which then need no pack
//! built first.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Cursor;
use std::ops::Range;
use std::path::{Path, PathBuf};

use memmap2::Mmap;
use zip::CompressionMethod;
use zip::ZipArchive;

use crate::Cause;

/// Why the store did not open or did not give an entry.
#[derive(Debug, thiserror::Error)]
pub enum MascotStoreError {
    /// The pack or directory could not be opened or mapped.
    #[error("open {}", path.display())]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The file is not a pack the store can serve, because the zip
    /// library cannot read it.
    #[error("{} is no mascot pack", path.display())]
    BadPack {
        path: PathBuf,
        #[source]
        source: Cause,
    },
    /// The file is a zip that breaks a rule of packs, such as an entry
    /// that is compressed.
    #[error("{} is no mascot pack: {reason}", path.display())]
    BadPackEntry { path: PathBuf, reason: String },
    /// The store holds no entry of this name.
    #[error("no mascot file {name}")]
    Missing { name: String },
    /// An entry of a directory exists but could not be read.
    #[error("read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// The mascot files by name, from a pack or a directory.
#[derive(Debug)]
pub struct MascotStore {
    source: Source,
}

#[derive(Debug)]
enum Source {
    Pack(Pack),
    Dir(PathBuf),
}

#[derive(Debug)]
struct Pack {
    map: Mmap,
    entries: BTreeMap<String, Range<usize>>,
}

impl MascotStore {
    /// A directory is served file by file, anything else is read as a
    /// pack.
    pub fn open(path: &Path) -> Result<Self, MascotStoreError> {
        let source = if path.is_dir() {
            Source::Dir(path.to_owned())
        } else {
            Source::Pack(Pack::open(path)?)
        };
        Ok(Self { source })
    }

    /// The bytes of `name`. A pack gives a slice of its map.
    pub fn read(&self, name: &str) -> Result<Cow<'_, [u8]>, MascotStoreError> {
        match &self.source {
            Source::Pack(pack) => pack
                .entries
                .get(name)
                .map(|range| Cow::Borrowed(&pack.map[range.clone()]))
                .ok_or_else(|| MascotStoreError::Missing {
                    name: name.to_owned(),
                }),
            Source::Dir(dir) => {
                // The mascot files sit flat in the directory. A name with a
                // separator or a dot-dot would leave it, and no pack holds
                // such an entry either.
                if name.contains(['/', '\\']) || name == ".." {
                    return Err(MascotStoreError::Missing {
                        name: name.to_owned(),
                    });
                }
                let path = dir.join(name);
                match std::fs::read(&path) {
                    Ok(bytes) => Ok(Cow::Owned(bytes)),
                    Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                        Err(MascotStoreError::Missing {
                            name: name.to_owned(),
                        })
                    }
                    Err(source) => Err(MascotStoreError::Read { path, source }),
                }
            }
        }
    }

    /// Every file name of the store, sorted.
    pub fn names(&self) -> Vec<String> {
        match &self.source {
            Source::Pack(pack) => pack.entries.keys().cloned().collect(),
            Source::Dir(dir) => {
                let mut names: Vec<String> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|entry| entry.path().is_file())
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect();
                names.sort();
                names
            }
        }
    }
}

impl Pack {
    fn open(path: &Path) -> Result<Self, MascotStoreError> {
        let file = File::open(path).map_err(|source| MascotStoreError::Open {
            path: path.to_owned(),
            source,
        })?;
        // SAFETY: the map is read only. Another process truncating the file
        // while it is mapped would fault a read of the cut pages (SIGBUS);
        // nothing in Torchsnap writes a pack in place.
        let map = unsafe { Mmap::map(&file) }.map_err(|source| MascotStoreError::Open {
            path: path.to_owned(),
            source,
        })?;
        let bad_pack = |source: zip::result::ZipError| MascotStoreError::BadPack {
            path: path.to_owned(),
            source: source.into(),
        };
        let bad_entry = |reason: String| MascotStoreError::BadPackEntry {
            path: path.to_owned(),
            reason,
        };

        let mut archive = ZipArchive::new(Cursor::new(&map[..])).map_err(bad_pack)?;
        let mut entries = BTreeMap::new();
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(bad_pack)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(bad_pack)?.into_owned();
            if entry.compression() != CompressionMethod::Stored {
                return Err(bad_entry(format!(
                    "{name} is compressed, entries must be stored"
                )));
            }
            let start = entry
                .data_start()
                .ok_or_else(|| bad_entry(format!("{name} has no data offset")))?;
            let range = usize::try_from(start)
                .ok()
                .zip(usize::try_from(entry.size()).ok())
                .and_then(|(start, size)| Some(start..start.checked_add(size)?))
                .filter(|range| range.end <= map.len())
                .ok_or_else(|| bad_entry(format!("{name} reaches past the end of the file")))?;
            entries.insert(name, range);
        }
        drop(archive);
        Ok(Self { map, entries })
    }
}

#[cfg(test)]
#[path = "mascot_store_tests.rs"]
mod tests;
