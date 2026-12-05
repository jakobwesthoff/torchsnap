// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot set behind one interface: the shipped pack `mascots.pack`
//! (ADR 0092) or a plain directory such as `assets/mascot/`.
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
mod tests {
    use std::io::Write as _;

    use zip::write::SimpleFileOptions;

    use super::*;

    fn write_pack(path: &Path, method: CompressionMethod, files: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(File::create(path).expect("create pack"));
        for (name, data) in files {
            writer
                .start_file(
                    *name,
                    SimpleFileOptions::default().compression_method(method),
                )
                .expect("start entry");
            writer.write_all(data).expect("write entry");
        }
        writer.finish().expect("finish pack");
    }

    const FILES: [(&str, &[u8]); 3] = [
        ("snappy-original-96.webp", b"RIFF-96-bytes"),
        ("snappy-original-192.webp", b"RIFF-192-bytes-longer"),
        ("mascots.json", b"{}"),
    ];

    fn pack_in(tmp: &Path) -> PathBuf {
        let path = tmp.join("mascots.pack");
        write_pack(&path, CompressionMethod::Stored, &FILES);
        path
    }

    fn dir_in(tmp: &Path) -> PathBuf {
        let dir = tmp.join("mascot");
        std::fs::create_dir(&dir).expect("create dir");
        for (name, data) in FILES {
            std::fs::write(dir.join(name), data).expect("write file");
        }
        dir
    }

    #[test]
    fn a_pack_reads_every_entry_by_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = MascotStore::open(&pack_in(tmp.path())).expect("opens");
        for (name, data) in FILES {
            assert_eq!(&*store.read(name).expect("entry"), data, "{name}");
        }
    }

    #[test]
    fn a_pack_lists_its_names_sorted() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = MascotStore::open(&pack_in(tmp.path())).expect("opens");
        assert_eq!(
            store.names(),
            [
                "mascots.json",
                "snappy-original-192.webp",
                "snappy-original-96.webp"
            ]
        );
    }

    #[test]
    fn a_pack_entry_is_a_slice_of_the_map_not_a_copy() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = MascotStore::open(&pack_in(tmp.path())).expect("opens");
        let bytes = store.read("mascots.json").expect("entry");
        assert!(matches!(bytes, Cow::Borrowed(_)));
    }

    #[test]
    fn a_directory_reads_and_lists_like_a_pack() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = MascotStore::open(&dir_in(tmp.path())).expect("opens");
        for (name, data) in FILES {
            assert_eq!(&*store.read(name).expect("file"), data, "{name}");
        }
        assert_eq!(
            store.names(),
            [
                "mascots.json",
                "snappy-original-192.webp",
                "snappy-original-96.webp"
            ]
        );
    }

    #[test]
    fn a_missing_entry_is_named_in_the_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for path in [pack_in(tmp.path()), dir_in(tmp.path())] {
            let store = MascotStore::open(&path).expect("opens");
            let error = store.read("snappy-nobody-96.webp").expect_err("not there");
            assert!(
                matches!(&error, MascotStoreError::Missing { name } if name == "snappy-nobody-96.webp"),
                "{error:?}"
            );
            assert_eq!(error.to_string(), "no mascot file snappy-nobody-96.webp");
            assert!(std::error::Error::source(&error).is_none());
        }
    }

    #[test]
    fn a_directory_does_not_serve_files_outside_itself() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = dir_in(tmp.path());
        std::fs::write(tmp.path().join("secret.txt"), b"x").expect("write");
        let store = MascotStore::open(&dir).expect("opens");
        for name in ["../secret.txt", "a/../../secret.txt", "..", "sub/file"] {
            assert!(
                matches!(store.read(name), Err(MascotStoreError::Missing { .. })),
                "{name}"
            );
        }
    }

    #[test]
    fn a_compressed_entry_fails_the_open() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("deflated.pack");
        write_pack(&path, CompressionMethod::Deflated, &FILES);
        let error = MascotStore::open(&path).expect_err("must be stored");
        assert!(
            matches!(&error, MascotStoreError::BadPackEntry { reason, .. } if reason.contains("must be stored")),
            "{error:?}"
        );
        assert!(
            error.to_string().contains("deflated.pack"),
            "the pack is named: {error}"
        );
    }

    #[test]
    fn a_file_that_is_no_zip_fails_the_open() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("junk.pack");
        std::fs::write(&path, b"this is not a zip file at all").expect("write");
        let error = MascotStore::open(&path).expect_err("no zip");
        assert!(
            matches!(&error, MascotStoreError::BadPack { .. }),
            "{error:?}"
        );
        let source = std::error::Error::source(&error).expect("the zip error is the source");
        assert!(source.downcast_ref::<zip::result::ZipError>().is_some());
        assert!(
            !error.to_string().contains(&source.to_string()),
            "Display does not repeat the source: {error}"
        );
    }

    #[test]
    fn a_path_that_does_not_exist_fails_the_open() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let error = MascotStore::open(&tmp.path().join("nowhere.pack")).expect_err("no file");
        assert!(matches!(error, MascotStoreError::Open { .. }), "{error:?}");
        let source = std::error::Error::source(&error).expect("the OS error is the source");
        assert!(source.downcast_ref::<std::io::Error>().is_some());
        assert!(
            !error.to_string().contains("No such file"),
            "Display does not repeat the source: {error}"
        );
    }

    #[test]
    fn a_truncated_pack_fails_the_open_instead_of_reading_past_the_map() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = pack_in(tmp.path());
        let bytes = std::fs::read(&path).expect("read");
        std::fs::write(&path, &bytes[..bytes.len() / 2]).expect("truncate");
        assert!(matches!(
            MascotStore::open(&path),
            Err(MascotStoreError::BadPack { .. })
        ));
    }

    #[test]
    fn an_empty_pack_opens_and_holds_nothing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("empty.pack");
        write_pack(&path, CompressionMethod::Stored, &[]);
        let store = MascotStore::open(&path).expect("an empty zip is valid");
        assert!(store.names().is_empty());
        assert!(store.read("mascots.json").is_err());
    }

    #[test]
    fn the_checkout_export_opens_as_a_directory() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/mascot");
        let store = MascotStore::open(&dir).expect("opens");
        assert!(store.read("mascots.json").is_ok());
        assert!(store.read("snappy-original-96.webp").is_ok());
    }
}
