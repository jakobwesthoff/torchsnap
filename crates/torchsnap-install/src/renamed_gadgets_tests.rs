// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_base::settings::memory::MemorySettings;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::store::{Durability, FileSettingsStore};
use torchsnap_gadget_manifest::test_support::{entry as address, gid};

use super::*;

const OLD: &str = "calculator";
const NEW: &str = "app-torchsnap-calculator";

fn temp_paths() -> (tempfile::TempDir, InstallPaths) {
    let root = tempfile::tempdir().expect("create temp app data dir");
    let paths = InstallPaths::new(root.path(), &root.path().join("cache"));
    (root, paths)
}

/// The settings file of the profile at `paths`, holding `json`.
fn settings_file(paths: &InstallPaths, json: &str) -> FileSettingsStore {
    let file = paths.app_data_dir.join("settings.json");
    std::fs::write(&file, json).expect("write settings.json");
    FileSettingsStore::open(file, Durability::Unsynced).expect("settings.json opens")
}

/// The keys and values of `settings.json` as it is on disk, each value
/// in its JSON text.
fn saved_settings(paths: &InstallPaths) -> Vec<(String, String)> {
    let file = paths.app_data_dir.join("settings.json");
    FileSettingsStore::open(file, Durability::Unsynced)
        .expect("settings.json opens")
        .entries()
        .into_iter()
        .map(|(key, value)| (key, value.to_string()))
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// A state tree for `id` holding a database file with `content`.
fn with_home(paths: &InstallPaths, id: &str, content: &[u8]) {
    let sql = paths.home(&gid(id)).join("sql");
    std::fs::create_dir_all(&sql).expect("create gadget home");
    std::fs::write(sql.join("storage.sqlite3"), content).expect("write gadget data");
}

fn home_content(paths: &InstallPaths, id: &str) -> Vec<u8> {
    std::fs::read(paths.home(&gid(id)).join("sql/storage.sqlite3")).expect("read gadget data")
}

fn frecency(paths: &InstallPaths) -> FrecencyStore {
    std::fs::create_dir_all(&paths.app_data_dir).expect("create app data dir");
    FrecencyStore::open(
        &paths.app_data_dir,
        &SettingsNotifier::new(),
        &MemorySettings::with_keys(&[]),
    )
    .expect("open the frecency database")
}

/// The number of usage events of each gadget, by id.
fn usage_by_gadget(paths: &InstallPaths) -> Vec<(String, u64)> {
    let mut usage: Vec<(String, u64)> = frecency(paths)
        .stats()
        .expect("read the frecency stats")
        .events_by_gadget
        .into_iter()
        .map(|(gadget, count)| (gadget.as_str().to_owned(), count))
        .collect();
    usage.sort();
    usage
}

#[test]
fn the_state_tree_settings_and_usage_of_an_old_id_move_to_the_new_id() {
    let (_root, paths) = temp_paths();
    with_home(&paths, OLD, b"history");
    std::fs::create_dir_all(paths.compile_cache(&gid(OLD))).expect("create compile cache");
    let usage = frecency(&paths);
    usage.record(&address(OLD, "1+1"));
    usage.record(&address(OLD, "2*3"));
    drop(usage);
    let settings = settings_file(
        &paths,
        r#"{
            "appearance.theme": "dark",
            "enabled.calculator": false,
            "gadgets.calculator.retention_days": 30,
            "gadgets.calculator.shortcut.copy": "cmd-c"
        }"#,
    );

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert_eq!(moved, vec![gid(OLD)]);
    assert!(!paths.home(&gid(OLD)).exists());
    assert_eq!(home_content(&paths, NEW), b"history");
    assert!(!paths.compile_cache(&gid(OLD)).exists());
    assert_eq!(usage_by_gadget(&paths), [(NEW.to_owned(), 2)]);
    assert_eq!(
        saved_settings(&paths),
        pairs(&[
            ("appearance.theme", r#""dark""#),
            ("enabled.app-torchsnap-calculator", "false"),
            ("gadgets.app-torchsnap-calculator.retention_days", "30"),
            (
                "gadgets.app-torchsnap-calculator.shortcut.copy",
                r#""cmd-c""#
            ),
        ])
    );
}

#[test]
fn every_renamed_gadget_moves_in_one_start_with_one_save() {
    let (_root, paths) = temp_paths();
    let old_keys: Vec<String> = RENAMED_GADGETS
        .iter()
        .map(|(old, _)| format!("enabled.{old}"))
        .collect();
    let settings =
        MemorySettings::with_keys(&old_keys.iter().map(String::as_str).collect::<Vec<_>>());

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert_eq!(moved.len(), RENAMED_GADGETS.len());
    let mut new_keys: Vec<String> = RENAMED_GADGETS
        .iter()
        .map(|(_, new)| format!("enabled.{new}"))
        .collect();
    new_keys.sort();
    assert_eq!(settings.keys(), new_keys);
    assert_eq!(settings.save_count(), 1);
}

#[test]
fn a_profile_without_old_state_is_left_alone() {
    let (_root, paths) = temp_paths();
    let settings = MemorySettings::with_keys(&["appearance.theme", "enabled.weather"]);

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert!(moved.is_empty());
    assert_eq!(settings.keys(), ["appearance.theme", "enabled.weather"]);
    assert_eq!(settings.save_count(), 0);
    assert!(!paths.app_data_dir.join("frecency.sqlite3").exists());
    assert!(!paths.app_data_dir.join("gadget-home").exists());
}

#[test]
fn a_second_start_moves_nothing() {
    let (_root, paths) = temp_paths();
    with_home(&paths, OLD, b"history");
    let settings = MemorySettings::with_keys(&["enabled.calculator"]);
    move_renamed_gadgets(&paths, &settings).expect("the first start moves");

    let moved = move_renamed_gadgets(&paths, &settings).expect("the second start succeeds");

    assert!(moved.is_empty());
    assert_eq!(settings.save_count(), 1);
    assert_eq!(home_content(&paths, NEW), b"history");
    assert_eq!(settings.keys(), ["enabled.app-torchsnap-calculator"]);
}

/// A start that stopped after the state tree moved left the settings
/// under the old id. The next start moves them.
#[test]
fn settings_left_under_the_old_id_move_after_the_state_tree_did() {
    let (_root, paths) = temp_paths();
    with_home(&paths, NEW, b"history");
    let settings = MemorySettings::with_keys(&["gadgets.calculator.retention_days"]);

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert_eq!(moved, vec![gid(OLD)]);
    assert_eq!(
        settings.keys(),
        ["gadgets.app-torchsnap-calculator.retention_days"]
    );
    assert_eq!(home_content(&paths, NEW), b"history");
}

/// A start that stopped after the usage history moved left the state
/// tree under the old id. The next start moves it, also for a gadget
/// without settings.
#[test]
fn a_state_tree_left_under_the_old_id_moves_without_settings() {
    let (_root, paths) = temp_paths();
    with_home(&paths, OLD, b"history");
    frecency(&paths).record(&address(NEW, "1+1"));
    let settings = MemorySettings::with_keys(&[]);

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert_eq!(moved, vec![gid(OLD)]);
    assert_eq!(home_content(&paths, NEW), b"history");
    assert_eq!(usage_by_gadget(&paths), [(NEW.to_owned(), 1)]);
    assert_eq!(settings.save_count(), 0);
}

/// A gadget compiled into an earlier release kept no state tree, and its
/// switch need not be in `settings.json`. Its usage history moves on its own.
#[test]
fn a_usage_history_without_other_state_moves() {
    let (_root, paths) = temp_paths();
    let usage = frecency(&paths);
    usage.record(&address("app-launcher", "/Applications/Firefox.app"));
    drop(usage);
    let settings = MemorySettings::with_keys(&[]);

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert_eq!(moved, vec![gid("app-launcher")]);
    assert_eq!(
        usage_by_gadget(&paths),
        [("app-torchsnap-launcher".to_owned(), 1)]
    );
    assert_eq!(settings.save_count(), 0);
}

#[test]
fn the_new_id_wins_where_both_ids_hold_state() {
    let (_root, paths) = temp_paths();
    with_home(&paths, OLD, b"old history");
    with_home(&paths, NEW, b"new history");
    let usage = frecency(&paths);
    usage.record(&address(OLD, "2*3"));
    usage.record(&address(NEW, "1+1"));
    drop(usage);
    let settings = settings_file(
        &paths,
        r#"{
            "enabled.calculator": false,
            "gadgets.app-torchsnap-calculator.retention_days": 30,
            "gadgets.calculator.retention_days": 7
        }"#,
    );

    move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert_eq!(home_content(&paths, NEW), b"new history");
    assert_eq!(home_content(&paths, OLD), b"old history");
    assert_eq!(usage_by_gadget(&paths), [(NEW.to_owned(), 2)]);
    assert_eq!(
        saved_settings(&paths),
        pairs(&[
            ("enabled.app-torchsnap-calculator", "false"),
            ("gadgets.app-torchsnap-calculator.retention_days", "30"),
        ])
    );
}

/// The old tree left beside the new one brings the old id back at every
/// start. Once nothing else is left to move, a start neither reports it
/// nor saves the settings for it.
#[test]
fn an_old_state_tree_beside_the_new_one_is_not_moved_again() {
    let (_root, paths) = temp_paths();
    with_home(&paths, OLD, b"old history");
    with_home(&paths, NEW, b"new history");
    let settings = MemorySettings::with_keys(&[]);

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert!(moved.is_empty());
    assert_eq!(settings.save_count(), 0);
    assert_eq!(home_content(&paths, OLD), b"old history");
    assert_eq!(home_content(&paths, NEW), b"new history");
}

#[test]
fn keys_of_ids_that_only_share_a_text_prefix_stay() {
    let (_root, paths) = temp_paths();
    let settings = MemorySettings::with_keys(&[
        "enabled.calculatorx",
        "gadgets.calculator-pro.x",
        "gadgets.calculatorx.y",
    ]);

    let moved = move_renamed_gadgets(&paths, &settings).expect("the move succeeds");

    assert!(moved.is_empty());
    assert_eq!(
        settings.keys(),
        [
            "enabled.calculatorx",
            "gadgets.calculator-pro.x",
            "gadgets.calculatorx.y"
        ]
    );
}

#[test]
fn a_failed_save_is_an_error() {
    let (_root, paths) = temp_paths();
    let settings = MemorySettings::with_keys(&["enabled.calculator"]).failing_save();

    assert!(move_renamed_gadgets(&paths, &settings).is_err());
}

/// A usage history that cannot be moved stops the move before the state
/// tree and the settings, so the next start tries the whole gadget again.
#[test]
fn a_usage_history_that_cannot_move_leaves_the_rest_under_the_old_id() {
    let (_root, paths) = temp_paths();
    with_home(&paths, OLD, b"history");
    std::fs::write(
        paths.app_data_dir.join("frecency.sqlite3"),
        b"not a database",
    )
    .expect("write a broken frecency database");
    let settings = MemorySettings::with_keys(&["enabled.calculator"]);

    assert!(move_renamed_gadgets(&paths, &settings).is_err());
    assert_eq!(home_content(&paths, OLD), b"history");
    assert_eq!(settings.keys(), ["enabled.calculator"]);
    assert_eq!(settings.save_count(), 0);
}
