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
