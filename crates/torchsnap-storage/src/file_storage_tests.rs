// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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

/// Makes `dir` read-only so no file can be created in it, and restores
/// it when dropped so the temp dir can be removed.
#[cfg(unix)]
struct Locked<'a>(&'a std::path::Path);

#[cfg(unix)]
impl<'a> Locked<'a> {
    fn new(dir: &'a std::path::Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).expect("lock");
        Self(dir)
    }
}

#[cfg(unix)]
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o755)).expect("unlock");
    }
}

#[cfg(unix)]
#[test]
fn a_store_that_cannot_write_its_temporary_file_keeps_the_old_blob() {
    // Creating the temporary file fails in a read-only shard directory.
    // A store that overwrote the blob in place would still succeed, as
    // the blob itself stays writable, and would replace the old bytes.
    let tmp = tempfile::tempdir().expect("temp dir");
    let storage = FileStorage::new(tmp.path().to_path_buf());
    let key = StorageKey::new("history-entry");
    storage.store(&key, b"old", "bin").expect("first store");
    let shard = storage
        .resolve(&key, "bin")
        .parent()
        .expect("shard")
        .to_path_buf();

    let locked = Locked::new(&shard);
    let result = storage.store(&key, b"new", "bin");
    drop(locked);

    assert!(result.is_err(), "the store reports the failed write");
    assert_eq!(
        storage.load(&key, "bin").expect("load"),
        Some(b"old".to_vec())
    );
}

#[cfg(unix)]
#[test]
fn a_failed_store_of_a_new_key_leaves_nothing_to_load() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let storage = FileStorage::new(tmp.path().to_path_buf());
    let key = StorageKey::new("never-stored");
    let shard = storage
        .resolve(&key, "bin")
        .parent()
        .expect("shard")
        .to_path_buf();
    std::fs::create_dir_all(&shard).expect("shard");

    let locked = Locked::new(&shard);
    let result = storage.store(&key, b"data", "bin");
    drop(locked);

    assert!(result.is_err());
    assert_eq!(storage.load(&key, "bin").expect("load"), None);
}

#[test]
fn a_store_replaces_the_blob_and_leaves_no_temporary_file() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let storage = FileStorage::new(tmp.path().to_path_buf());
    let key = StorageKey::new("history-entry");

    storage.store(&key, b"old", "bin").expect("first store");
    storage.store(&key, b"newer", "bin").expect("second store");

    assert_eq!(
        storage.load(&key, "bin").expect("load"),
        Some(b"newer".to_vec())
    );
    let shard = storage
        .resolve(&key, "bin")
        .parent()
        .expect("shard")
        .to_path_buf();
    let files: Vec<_> = std::fs::read_dir(shard)
        .expect("read shard")
        .flatten()
        .collect();
    assert_eq!(files.len(), 1, "only the blob is left in the shard");
}

#[test]
fn entries_skips_a_temporary_file_a_crash_left_behind() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let storage = FileStorage::new(tmp.path().to_path_buf());
    let key = StorageKey::new("kept");
    storage.store(&key, b"data", "bin").expect("stored");
    let shard = storage
        .resolve(&key, "bin")
        .parent()
        .expect("shard")
        .to_path_buf();
    std::fs::write(shard.join(".tmpAbC123"), "half a blob").expect("leftover");

    let found: Vec<_> = storage
        .entries()
        .map(|(key, ext, _)| (key.to_string(), ext))
        .collect();

    assert_eq!(found, vec![(key.to_string(), "bin".to_string())]);
}

#[test]
fn a_store_creates_the_shard_directory() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let storage = FileStorage::new(tmp.path().join("not-yet"));
    let key = StorageKey::new("fresh");

    storage.store(&key, b"data", "png").expect("store");

    assert_eq!(
        storage.load(&key, "png").expect("load"),
        Some(b"data".to_vec())
    );
}
