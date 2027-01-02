// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::paths::UNINSTALL_UNFINISHED;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};

fn temp_paths() -> (tempfile::TempDir, InstallPaths) {
    let root = tempfile::tempdir().expect("create temp app data dir");
    let paths = InstallPaths::new(root.path(), &root.path().join("cache"));
    (root, paths)
}

#[test]
fn publish_leaves_only_the_final_archive() {
    let (_root, paths) = temp_paths();
    let source = tempfile::NamedTempFile::new().expect("create source file");
    std::fs::write(source.path(), b"archive bytes").expect("write source");

    publish(&paths, source.path(), &gid("weather")).expect("publish should succeed");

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

use torchsnap_base::settings::memory::MemorySettings;

fn with_gadget_state(paths: &InstallPaths, id: &str) {
    std::fs::create_dir_all(paths.home(&gid(id))).expect("create gadget home");
    std::fs::write(paths.home(&gid(id)).join("storage.sqlite3"), b"db").expect("write gadget data");
}

#[test]
fn uninstalling_a_registered_gadget_removes_its_archive_and_leaves_its_data_and_a_marker() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"archive").expect("write archive");
    with_gadget_state(&paths, "weather");

    remove_user_gadget(&paths, &gid("weather"), true).expect("removal should succeed");

    let entries: Vec<_> = std::fs::read_dir(&paths.gadgets_dir)
        .expect("gadgets dir exists")
        .map(|e| e.expect("dir entry").file_name())
        .collect();
    assert_eq!(entries, vec![".weather.uninstall"]);
    assert!(paths.home(&gid("weather")).join("storage.sqlite3").exists());
}

#[test]
fn uninstalling_a_gadget_that_never_loaded_leaves_nothing_behind() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v2").expect("write archive");

    remove_user_gadget(&paths, &gid("weather"), false).expect("removal should succeed");

    assert!(!paths.archive(&gid("weather")).exists());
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

/// The compiled code would only be rebuilt from an archive that is gone,
/// so it goes with the gadget.
#[test]
fn startup_processing_deletes_the_compiled_code_of_the_gadget() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    let compiled = paths.compile_cache(&gid("weather"));
    std::fs::create_dir_all(&compiled).expect("create compile cache");
    std::fs::write(compiled.join("code.cwasm"), b"code").expect("write compiled code");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");

    process_uninstall_markers(&paths, &MemorySettings::with_keys(&[]))
        .expect("processing should succeed");

    assert!(!compiled.exists());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
}

#[test]
fn startup_processing_deletes_only_the_cached_icons_of_the_gadget() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    let icons = torchsnap_base::app_dirs::icon_cache_dir(&paths.app_cache_dir);
    for id in ["weather", "calc"] {
        std::fs::create_dir_all(icons.join(id).join("ab")).expect("create icon cache");
        std::fs::write(icons.join(id).join("ab/abcd.webp"), b"icon").expect("write icon");
    }
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");

    process_uninstall_markers(&paths, &MemorySettings::with_keys(&[]))
        .expect("processing should succeed");

    assert!(!icons.join("weather").exists());
    assert!(icons.join("calc/ab/abcd.webp").exists());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
}

/// A compile cache that cannot be removed keeps the marker, so the next
/// start tries again, as it does for the gadget's home.
#[cfg(unix)]
#[test]
fn startup_processing_keeps_the_marker_when_the_compiled_code_stays() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    let compiled = paths.compile_cache(&gid("weather"));
    std::fs::create_dir_all(&compiled).expect("create compile cache");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    let _locked = torchsnap_test_support::ReadOnlyDir::new(
        compiled
            .parent()
            .expect("the cache has a parent")
            .to_path_buf(),
    );

    assert!(process_uninstall_markers(&paths, &MemorySettings::with_keys(&[])).is_err());
    assert!(paths.uninstall_marker(&gid("weather")).exists());
}

/// A gadget installed later under the same id must not read the usage
/// history of the one that went.
#[test]
fn startup_processing_deletes_the_usage_history_of_the_gadget() {
    use torchsnap_base::settings::notifier::SettingsNotifier;
    use torchsnap_gadget_services::host_api::frecency::FrecencyStore;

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
    let item = |id| torchsnap_gadget_manifest::ItemId::new(id);
    let weather = reopened.scores(&gid("weather"), &[&item("item-1")]);
    assert!(weather.is_empty(), "{weather:?}");
    let calc = reopened.scores(&gid("calc"), &[&item("item-2")]);
    assert!(calc.contains_key("item-2"), "{calc:?}");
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
    with_gadget_state(&paths, "app-torchsnap-calendar");
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("write marker");
    let settings = MemorySettings::with_keys(&["enabled.app-torchsnap-calendar"]);

    process_uninstall_markers(&paths, &settings).expect("processing should succeed");

    assert!(
        paths
            .home(&gid("app-torchsnap-calendar"))
            .join("storage.sqlite3")
            .exists()
    );
    assert_eq!(settings.keys(), vec!["enabled.app-torchsnap-calendar"]);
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
// Crash points of an uninstall
// =========================================================

fn files_of(paths: &InstallPaths) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(&paths.gadgets_dir)
        .expect("gadgets dir exists")
        .map(|e| {
            e.expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// A stop right after the marker was written leaves the gadget's archive
/// in place. The marker says the uninstall is unfinished, so the start
/// removes the archive with the data instead of loading it on empty data.
#[test]
fn a_start_after_a_stop_with_the_marker_written_and_the_archive_left_finishes_the_uninstall() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");
    with_gadget_state(&paths, "weather");
    std::fs::write(
        paths.uninstall_marker(&gid("weather")),
        UNINSTALL_UNFINISHED,
    )
    .expect("write marker");

    process_uninstall_markers(&paths, &MemorySettings::with_keys(&[])).expect("start");

    assert!(files_of(&paths).is_empty());
    assert!(!paths.home(&gid("weather")).exists());
}

#[test]
fn a_start_after_a_stop_with_the_archive_removed_and_the_marker_unfinished_deletes_the_data() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    with_gadget_state(&paths, "weather");
    std::fs::write(
        paths.uninstall_marker(&gid("weather")),
        UNINSTALL_UNFINISHED,
    )
    .expect("write marker");

    process_uninstall_markers(&paths, &MemorySettings::with_keys(&[])).expect("start");

    assert!(files_of(&paths).is_empty());
    assert!(!paths.home(&gid("weather")).exists());
}

#[test]
fn a_start_after_a_stop_with_the_directory_form_left_removes_it() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(paths.directory(&gid("weather"))).expect("directory form");
    std::fs::write(
        paths.uninstall_marker(&gid("weather")),
        UNINSTALL_UNFINISHED,
    )
    .expect("write marker");

    process_uninstall_markers(&paths, &MemorySettings::with_keys(&[])).expect("start");

    assert!(files_of(&paths).is_empty());
}

/// An uninstall that fails at the archive has written its marker first,
/// unfinished, so the next start completes what the failed call began.
#[test]
fn an_uninstall_that_cannot_remove_the_archive_leaves_an_unfinished_marker() {
    let (_root, paths) = temp_paths();
    // A non-empty directory under the archive's name makes `remove_file` fail.
    std::fs::create_dir_all(paths.archive(&gid("weather")).join("inside")).expect("blocker");
    with_gadget_state(&paths, "weather");

    assert!(remove_user_gadget(&paths, &gid("weather"), true).is_err());

    assert_eq!(
        read(&paths.uninstall_marker(&gid("weather"))),
        UNINSTALL_UNFINISHED
    );
    assert!(paths.home(&gid("weather")).join("storage.sqlite3").exists());
}

/// After a failed uninstall the same session may install the id again.
/// Its archive must outlive the start, which an unfinished marker would
/// not allow.
#[test]
fn publishing_after_a_failed_uninstall_finishes_its_marker_so_the_archive_survives_the_start() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(
        paths.uninstall_marker(&gid("weather")),
        UNINSTALL_UNFINISHED,
    )
    .expect("write marker");

    publish(&paths, source_file(b"v2").path(), &gid("weather")).expect("install");
    process_uninstall_markers(&paths, &MemorySettings::with_keys(&[])).expect("start");

    assert_eq!(read(&paths.archive(&gid("weather"))), b"v2");
}

#[test]
fn a_finished_uninstall_leaves_an_empty_marker() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");

    remove_user_gadget(&paths, &gid("weather"), true).expect("uninstall");

    assert_eq!(read(&paths.uninstall_marker(&gid("weather"))), b"");
}

// =========================================================
// Publishing over an archive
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
fn publishing_over_an_archive_replaces_it_and_leaves_no_other_file() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");

    publish(&paths, source_file(b"v2").path(), &gid("weather")).expect("replace should succeed");

    let entries: Vec<_> = std::fs::read_dir(&paths.gadgets_dir)
        .expect("gadgets dir exists")
        .map(|e| e.expect("dir entry").file_name())
        .collect();
    assert_eq!(entries, vec!["weather.torchsnap"]);
    assert_eq!(read(&paths.archive(&gid("weather"))), b"v2");
}

/// The rename unlinks the old archive, so a running gadget that holds it
/// open keeps reading the same bytes after the replace.
#[cfg(unix)]
#[test]
fn publishing_over_an_archive_keeps_the_old_one_readable_through_an_open_handle() {
    use std::io::Read as _;

    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");
    let mut open_handle =
        std::fs::File::open(paths.archive(&gid("weather"))).expect("open archive");

    publish(&paths, source_file(b"v2").path(), &gid("weather")).expect("replace");

    let mut contents = Vec::new();
    open_handle
        .read_to_end(&mut contents)
        .expect("read through old handle");
    assert_eq!(contents, b"v1");
}

#[test]
fn removing_an_archive_leaves_an_open_handle_readable() {
    use std::io::Read as _;

    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write installed archive");
    let mut open_handle =
        std::fs::File::open(paths.archive(&gid("weather"))).expect("open archive");

    remove_user_gadget(&paths, &gid("weather"), true).expect("uninstall");

    let mut contents = Vec::new();
    open_handle
        .read_to_end(&mut contents)
        .expect("read through old handle");
    assert_eq!(contents, b"v1");
}

/// A copy that fails leaves the archive in place: the old file is only
/// replaced by the rename of a complete copy.
#[test]
fn a_publish_whose_copy_fails_leaves_the_archive_alone() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::write(paths.archive(&gid("weather")), b"v1").expect("write archive");

    let missing = paths.app_data_dir.join("no-such-source");
    let result = publish(&paths, &missing, &gid("weather"));

    assert!(result.is_err());
    assert_eq!(read(&paths.archive(&gid("weather"))), b"v1");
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
