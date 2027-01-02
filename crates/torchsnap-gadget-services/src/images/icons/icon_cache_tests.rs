// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use image::{DynamicImage, ImageBuffer, Rgba};
use std::time::Duration;
use tempfile::TempDir;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn the_change_time_of_an_existing_source_is_returned() {
    let tmp = tempfile::tempdir().expect("temp dir");
    assert!(source_changed_at(tmp.path()).is_some());
}

#[test]
fn an_unreadable_source_change_time_is_none_and_logs_the_cause_at_debug() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let missing = tmp.path().join("Gone.app");

    let mut changed_at = Some(SystemTime::UNIX_EPOCH);
    let records =
        torchsnap_test_support::log_capture::capture(|| changed_at = source_changed_at(&missing));

    assert_eq!(changed_at, None);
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
        debug[0].starts_with("Could not remove an unused icon from the cache: delete "),
        "{}",
        debug[0]
    );
}

/// Sets the modification time of the file at `path` to `age` ago.
fn date_back(path: &Path, age: Duration) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open the file")
        .set_modified(SystemTime::now() - age)
        .expect("set the modification time");
}

#[test]
fn a_source_put_in_place_with_an_older_modification_time_is_drawn_again() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let cache = IconCache::new(tmp.path().join("cache"));
    let key = StorageKey::new("notes");
    let drawings = std::cell::Cell::new(0);
    let draw = |source_time| {
        cache
            .ensure_icon(&gid("weather"), &key, source_time, || {
                drawings.set(drawings.get() + 1);
                Ok(Some(DynamicImage::new_rgba8(8, 8)))
            })
            .expect("an icon")
    };
    // The times are set on both sides, as the file system's clock may not
    // move between two writes of a test.
    date_back(draw(None).path(), Duration::from_secs(60 * 60));
    let source = tmp.path().join("Notes");
    std::fs::write(&source, "an update").expect("put the source in place");
    date_back(&source, Duration::from_secs(2 * 60 * 60));

    draw(source_changed_at(&source));

    assert_eq!(drawings.get(), 2);
}

fn test_image() -> DynamicImage {
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(32, 32, Rgba([255, 0, 0, 255]));
    DynamicImage::ImageRgba8(img)
}

#[test]
fn ensure_icon_caches_on_miss() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let key = StorageKey::new("test-app");

    let path = cache.ensure_icon(&gid("test-gadget"), &key, None, || Ok(Some(test_image())));
    assert!(path.is_some(), "should return a cached path");
    let path = path.unwrap();
    assert!(
        path.path().extension() == Some("webp".as_ref()),
        "cached file should be WebP"
    );
    assert!(path.path().exists(), "cached file should exist on disk");
}

#[test]
fn ensure_icon_returns_cached_on_hit() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let key = StorageKey::new("test-app");

    let first = cache
        .ensure_icon(&gid("test-gadget"), &key, None, || Ok(Some(test_image())))
        .expect("first call");

    let mut called = false;
    let second = cache
        .ensure_icon(&gid("test-gadget"), &key, None, || {
            called = true;
            Ok(Some(test_image()))
        })
        .expect("second call");

    assert_eq!(first, second, "should return same path on cache hit");
    assert!(!called, "image_fn should not be called on cache hit");
}

#[test]
fn ensure_icon_returns_none_when_image_fn_returns_none() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let key = StorageKey::new("no-icon");

    let path = cache.ensure_icon(&gid("test-gadget"), &key, None, || Ok(None));
    assert!(path.is_none(), "should return None when no icon available");
}

#[test]
fn ensure_icon_returns_none_when_image_fn_errors() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let key = StorageKey::new("error-icon");

    let path = cache.ensure_icon(&gid("test-gadget"), &key, None, || {
        Err(anyhow::anyhow!("image extraction failed"))
    });
    assert!(path.is_none(), "should return None on error");
}

#[test]
fn cleanup_removes_orphaned_entries() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let keep_key = StorageKey::new("keep");
    let orphan_key = StorageKey::new("orphan");

    cache
        .ensure_icon(&gid("test-gadget"), &keep_key, None, || {
            Ok(Some(test_image()))
        })
        .expect("cache keep");
    let orphan_path = cache
        .ensure_icon(&gid("test-gadget"), &orphan_key, None, || {
            Ok(Some(test_image()))
        })
        .expect("cache orphan");

    assert!(orphan_path.path().exists());

    let mut valid_keys = std::collections::HashSet::new();
    valid_keys.insert(keep_key);
    cache.cleanup(&gid("test-gadget"), &valid_keys);

    assert!(
        !orphan_path.path().exists(),
        "orphaned icon should be removed after cleanup"
    );
}
