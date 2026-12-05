// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
