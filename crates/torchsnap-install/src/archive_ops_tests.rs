// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};

fn temp_paths() -> (tempfile::TempDir, InstallPaths) {
    let root = tempfile::tempdir().expect("create temp app data dir");
    let paths = InstallPaths::new(root.path());
    (root, paths)
}

#[test]
fn publish_fresh_leaves_only_the_final_archive() {
    let (_root, paths) = temp_paths();
    let source = tempfile::NamedTempFile::new().expect("create source file");
    std::fs::write(source.path(), b"archive bytes").expect("write source");

    publish_fresh(&paths, source.path(), &gid("weather")).expect("publish should succeed");

    let entries: Vec<_> = std::fs::read_dir(&paths.gadgets_dir)
        .expect("gadgets dir exists")
        .map(|e| e.expect("dir entry").file_name())
        .collect();
    assert_eq!(entries, vec!["weather.torchsnap"]);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("read published"),
        b"archive bytes"
    );
}

#[test]
fn remove_reports_an_absent_archive() {
    let (_root, paths) = temp_paths();

    let removal =
        remove_user_gadget(&paths, &gid("weather"), false).expect("removal should succeed");

    assert_eq!(
        removal,
        Removal {
            archive_removed: false,
            directory_removed: false,
        }
    );
}

#[test]
fn remove_reports_both_forms_when_present() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(paths.directory(&gid("weather"))).expect("create directory form");
    std::fs::write(paths.archive(&gid("weather")), b"archive").expect("write archive");

    let removal =
        remove_user_gadget(&paths, &gid("weather"), false).expect("removal should succeed");

    assert_eq!(
        removal,
        Removal {
            archive_removed: true,
            directory_removed: true,
        }
    );
}

// =========================================================
// Deferred uninstall cleanup
// =========================================================

use torchsnap_settings::memory::MemorySettings;

fn with_gadget_state(paths: &InstallPaths, id: &str) {
    std::fs::create_dir_all(paths.home(&gid(id))).expect("create gadget home");
    std::fs::write(paths.home(&gid(id)).join("storage.sqlite3"), b"db").expect("write gadget data");
}

#[test]
fn uninstalling_a_registered_gadget_keeps_its_archive_for_undo() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"archive").expect("write archive");
    with_gadget_state(&paths, "weather");

    remove_user_gadget(&paths, &gid("weather"), true).expect("removal should succeed");

    assert!(!paths.archive(&gid("weather")).exists());
    assert_eq!(read(&paths.backup(&gid("weather"))), b"archive");
    assert!(paths.home(&gid("weather")).join("storage.sqlite3").exists());
    assert!(paths.uninstall_marker(&gid("weather")).exists());
}

/// After a replace the backup already holds the archive that loaded
/// at startup; uninstalling keeps that one and drops the newer copy.
#[test]
fn uninstalling_after_a_replace_keeps_the_startup_backup() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");
    publish_replace(&paths, source_file(b"v2").path(), &gid("weather")).expect("replace");

    remove_user_gadget(&paths, &gid("weather"), true).expect("removal should succeed");

    assert!(!paths.archive(&gid("weather")).exists());
    assert_eq!(read(&paths.backup(&gid("weather"))), b"v1");
}

#[test]
fn uninstalling_a_gadget_that_never_loaded_leaves_nothing_behind() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v2").expect("write archive");
    std::fs::write(paths.backup(&gid("weather")), b"v1").expect("write backup");

    remove_user_gadget(&paths, &gid("weather"), false).expect("removal should succeed");

    assert!(!paths.archive(&gid("weather")).exists());
    assert!(!paths.backup(&gid("weather")).exists());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
}

#[test]
fn startup_processing_deletes_state_settings_and_marker() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    with_gadget_state(&paths, "weather");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    let settings = MemorySettings::with_keys(&[
        "enabled.weather",
        "gadgets.weather.city",
        "appearance.theme",
    ]);

    let cleaned = process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    assert_eq!(cleaned, vec!["weather"]);
    assert!(!paths.home(&gid("weather")).exists());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
    assert_eq!(settings.keys(), vec!["appearance.theme"]);
}

/// A gadget installed later under the same id must not read the usage
/// history of the one that went.
#[test]
fn startup_processing_deletes_the_usage_history_of_the_gadget() {
    use torchsnap_host_api::frecency::FrecencyStore;
    use torchsnap_settings::notifier::SettingsNotifier;

    let (root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    let settings = MemorySettings::with_keys(&[]);
    let frecency = FrecencyStore::open(root.path(), &SettingsNotifier::new(), &settings)
        .expect("opens the store");
    frecency.record(&address("weather", "item-1"));
    frecency.record(&address("calc", "item-2"));
    drop(frecency);
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");

    process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    let reopened = FrecencyStore::open(root.path(), &SettingsNotifier::new(), &settings)
        .expect("reopens the store");
    assert_eq!(reopened.score(&address("weather", "item-1")), 0);
    assert!(reopened.score(&address("calc", "item-2")) > 0);
}

/// Uninstall followed by reinstall before restart: the new archive
/// stays, and it starts with empty data.
#[test]
fn startup_processing_keeps_a_reinstalled_archive() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    with_gadget_state(&paths, "weather");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    std::fs::write(paths.archive(&gid("weather")), b"new archive")
        .expect("write reinstalled archive");
    let settings = MemorySettings::with_keys(&[]);

    process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    assert!(paths.archive(&gid("weather")).exists());
    assert!(!paths.home(&gid("weather")).exists());
}

#[test]
fn startup_processing_twice_is_harmless() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    with_gadget_state(&paths, "weather");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    let settings = MemorySettings::with_keys(&[]);

    process_uninstall_markers(&paths, &settings).expect("first run should succeed");
    let second = process_uninstall_markers(&paths, &settings).expect("second run should succeed");

    assert!(second.is_empty());
}

#[test]
fn startup_processing_leaves_other_gadgets_alone() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    with_gadget_state(&paths, "weather");
    with_gadget_state(&paths, "calendar");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    let settings = MemorySettings::with_keys(&["enabled.calendar"]);

    process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    assert!(
        paths
            .home(&gid("calendar"))
            .join("storage.sqlite3")
            .exists()
    );
    assert_eq!(settings.keys(), vec!["enabled.calendar"]);
}

/// Marker names become paths under `gadget-home/`, so a name that
/// is not a valid gadget id (`..`, uppercase, spaces) must never
/// be acted on.
#[test]
fn startup_processing_ignores_markers_with_invalid_ids() {
    let (root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::create_dir_all(root.path().join("precious")).expect("create unrelated dir");
    for name in [
        "...uninstall",
        ".Weather.uninstall",
        ".we ather.uninstall",
        ".uninstall",
    ] {
        std::fs::write(paths.gadgets_dir.join(name), b"").expect("write bogus marker");
    }
    let settings = MemorySettings::with_keys(&[]);

    let cleaned = process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    assert!(cleaned.is_empty());
    assert!(root.path().join("precious").exists());
}

/// If the settings cannot be saved the marker stays, so the next
/// start retries the cleanup instead of forgetting it.
#[test]
fn startup_processing_keeps_the_marker_when_saving_fails() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    let settings = MemorySettings::with_keys(&["enabled.weather"]).failing_save();

    assert!(process_uninstall_markers(&paths, &settings).is_err());
    assert!(paths.uninstall_marker(&gid("weather")).exists());
}

#[test]
fn startup_processing_without_a_gadgets_dir_does_nothing() {
    let (_root, paths) = temp_paths();
    let settings = MemorySettings::with_keys(&[]);

    let cleaned = process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    assert!(cleaned.is_empty());
}

// =========================================================
// Replace, backup and undo
// =========================================================

fn source_file(contents: &[u8]) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().expect("create source file");
    std::fs::write(file.path(), contents).expect("write source");
    file
}

fn read(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).expect("read file")
}

#[test]
fn replace_backs_up_the_current_archive_and_publishes_the_new_one() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");
    let v2 = source_file(b"v2");

    publish_replace(&paths, v2.path(), &gid("weather")).expect("replace should succeed");

    assert_eq!(read(&paths.archive(&gid("weather"))), b"v2");
    assert_eq!(read(&paths.backup(&gid("weather"))), b"v1");
}

/// The backup holds what ran when the session started, so a second
/// replace must not overwrite it with the intermediate version.
#[test]
fn a_second_replace_keeps_the_original_backup() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");
    publish_replace(&paths, source_file(b"v2").path(), &gid("weather")).expect("first replace");

    publish_replace(&paths, source_file(b"v3").path(), &gid("weather")).expect("second replace");

    assert_eq!(read(&paths.archive(&gid("weather"))), b"v3");
    assert_eq!(read(&paths.backup(&gid("weather"))), b"v1");
}

/// Renaming keeps the inode, so a running gadget that holds the old
/// archive open keeps reading the same bytes after the replace.
#[cfg(unix)]
#[test]
fn replace_keeps_the_old_archive_readable_through_an_open_handle() {
    use std::io::Read as _;

    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");
    let mut open_handle =
        std::fs::File::open(paths.archive(&gid("weather"))).expect("open archive");

    publish_replace(&paths, source_file(b"v2").path(), &gid("weather")).expect("replace");

    let mut contents = Vec::new();
    open_handle
        .read_to_end(&mut contents)
        .expect("read through old handle");
    assert_eq!(contents, b"v1");
}

#[test]
fn restoring_the_backup_puts_it_back_in_place() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");
    publish_replace(&paths, source_file(b"v2").path(), &gid("weather")).expect("replace");

    let restored = restore_backup(&paths, &gid("weather")).expect("restore should succeed");

    assert!(restored);
    assert_eq!(read(&paths.archive(&gid("weather"))), b"v1");
    assert!(!paths.backup(&gid("weather")).exists());
}

#[test]
fn restoring_without_a_backup_reports_it() {
    let (_root, paths) = temp_paths();

    assert!(!restore_backup(&paths, &gid("weather")).expect("restore should succeed"));
}

#[test]
fn removing_the_archive_and_the_marker() {
    let (_root, paths) = temp_paths();
    publish_fresh(&paths, source_file(b"v1").path(), &gid("weather")).expect("fresh install");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");

    remove_archive(&paths, &gid("weather")).expect("remove archive");
    remove_marker(&paths, &gid("weather")).expect("remove marker");

    assert!(!paths.archive(&gid("weather")).exists());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
    // Both are fine to call when there is nothing to remove.
    remove_archive(&paths, &gid("weather")).expect("remove absent archive");
    remove_marker(&paths, &gid("weather")).expect("remove absent marker");
}

#[test]
fn startup_removes_leftover_backups_only() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.backup(&gid("weather")), b"v1").expect("write backup");
    std::fs::write(paths.archive(&gid("weather")), b"v2").expect("write archive");
    std::fs::write(paths.uninstall_marker(&gid("calendar")), b"").expect("write marker");

    remove_stale_backups(&paths).expect("sweep should succeed");

    assert!(!paths.backup(&gid("weather")).exists());
    assert!(paths.archive(&gid("weather")).exists());
    assert!(paths.uninstall_marker(&gid("calendar")).exists());
}

// A stop between the backup rename and the step after it leaves a backup
// with no archive and no marker. The next start runs the same two steps
// as `run_startup`: the uninstall markers, then the backup sweep.
fn start(paths: &InstallPaths) {
    process_uninstall_markers(paths, &MemorySettings::with_keys(&[])).expect("markers");
    remove_stale_backups(paths).expect("sweep");
}

#[test]
fn a_stop_after_the_backup_rename_of_a_replace_keeps_the_old_archive() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");
    std::fs::rename(
        paths.archive(&gid("weather")),
        paths.backup(&gid("weather")),
    )
    .expect("rename");

    start(&paths);

    assert_eq!(read(&paths.archive(&gid("weather"))), b"v1");
    assert!(!paths.backup(&gid("weather")).exists());
}

#[test]
fn a_stop_after_the_backup_rename_of_an_uninstall_keeps_the_gadget_whole() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");
    with_gadget_state(&paths, "weather");
    std::fs::rename(
        paths.archive(&gid("weather")),
        paths.backup(&gid("weather")),
    )
    .expect("rename");

    start(&paths);

    assert_eq!(read(&paths.archive(&gid("weather"))), b"v1");
    assert!(paths.home(&gid("weather")).join("storage.sqlite3").exists());
}

#[test]
fn a_finished_uninstall_leaves_no_archive_after_the_next_start() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");
    with_gadget_state(&paths, "weather");
    remove_user_gadget(&paths, &gid("weather"), true).expect("uninstall");

    start(&paths);

    assert!(!paths.archive(&gid("weather")).exists());
    assert!(!paths.backup(&gid("weather")).exists());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
    assert!(!paths.home(&gid("weather")).exists());
}

#[test]
fn an_uninstall_whose_cleanup_failed_is_not_undone_by_the_backup_sweep() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");
    remove_user_gadget(&paths, &gid("weather"), true).expect("uninstall");

    // The marker step failed at this start, so its marker is still there.
    remove_stale_backups(&paths).expect("sweep");

    assert!(!paths.archive(&gid("weather")).exists());
    assert!(!paths.backup(&gid("weather")).exists());
    assert!(paths.uninstall_marker(&gid("weather")).exists());
}

#[test]
fn a_replace_whose_copy_fails_puts_the_archive_back() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");

    let missing = paths.app_data_dir.join("no-such-source");
    let result = publish_replace(&paths, &missing, &gid("weather"));

    assert!(result.is_err());
    assert_eq!(read(&paths.archive(&gid("weather"))), b"v1");
    assert!(!paths.backup(&gid("weather")).exists());
}

#[test]
fn startup_backup_sweep_without_a_gadgets_dir_does_nothing() {
    let (_root, paths) = temp_paths();

    remove_stale_backups(&paths).expect("sweep should succeed");
}

// =========================================================
// Reopening Settings after a restart
// =========================================================

#[test]
fn the_reopen_marker_is_taken_once() {
    let (_root, paths) = temp_paths();

    assert!(!take_reopen_marker(&paths).expect("take without marker"));

    write_reopen_marker(&paths).expect("write marker");

    assert!(take_reopen_marker(&paths).expect("take the marker"));
    assert!(!take_reopen_marker(&paths).expect("take again"));
}
