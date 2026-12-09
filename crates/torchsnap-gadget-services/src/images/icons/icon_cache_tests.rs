// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn the_mtime_of_an_existing_source_is_returned() {
    let tmp = tempfile::tempdir().expect("temp dir");
    assert!(source_mtime(tmp.path()).is_some());
}

#[test]
fn an_unreadable_source_mtime_is_none_and_logs_the_cause_at_debug() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let missing = tmp.path().join("Gone.app");

    let mut mtime = Some(SystemTime::UNIX_EPOCH);
    let records = torchsnap_test_support::log_capture::capture(|| mtime = source_mtime(&missing));

    assert_eq!(mtime, None);
    let debug: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Debug)
        .collect();
    assert_eq!(debug.len(), 1, "{records:?}");
    assert!(
        debug[0].message.contains("Gone.app")
            && debug[0].message.contains("No such file or directory"),
        "{}",
        debug[0].message
    );
}

#[test]
fn a_cleanup_leaves_a_file_whose_name_is_no_storage_key() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let shard = tmp.path().join("weather").join("ab");
    std::fs::create_dir_all(&shard).expect("mkdir");
    std::fs::write(shard.join("a.png"), "x").expect("write stray");

    cache.cleanup(&gid("weather"), &HashSet::new());

    assert!(shard.join("a.png").exists());
}

#[test]
fn a_cleanup_that_cannot_delete_an_icon_logs_the_cause_at_debug() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let orphan = StorageKey::new("orphan");
    let gadget = cache.storage.scoped("weather");
    gadget
        .store(&orphan, b"icon", ICON_EXT)
        .expect("icon stored");
    let shard = gadget
        .resolve(&orphan, ICON_EXT)
        .parent()
        .expect("shard directory")
        .to_owned();
    let _locked = torchsnap_test_support::ReadOnlyDir::new(shard);

    let records = torchsnap_test_support::log_capture::capture(|| {
        cache.cleanup(&gid("weather"), &HashSet::new())
    });

    let debug: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Debug)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(debug.len(), 1, "{records:?}");
    assert!(
        debug[0].starts_with("icon cache: remove an unused icon of weather: delete "),
        "{}",
        debug[0]
    );
}
