// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;
use torchsnap_gadget_manifest::test_support::gid;

use super::*;

fn store() -> (tempfile::TempDir, Arc<dyn SettingsStore>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens"),
    );
    (dir, store)
}

#[test]
fn init_fills_missing_keys_and_keeps_stored_values() {
    let (_dir, store) = store();
    store.set(
        "gadgets.app-torchsnap-clipboard-manager.retention_days",
        json!(7),
    );

    SettingsInit::from_store(&store, "gadgets.app-torchsnap-clipboard-manager.")
        .ensure("retention_days", 30)
        .ensure("track_images", true)
        .apply(&store, "gadgets.app-torchsnap-clipboard-manager.");

    assert_eq!(
        store.get("gadgets.app-torchsnap-clipboard-manager.retention_days"),
        Some(json!(7))
    );
    assert_eq!(
        store.get("gadgets.app-torchsnap-clipboard-manager.track_images"),
        Some(json!(true))
    );
}

#[test]
fn init_only_sees_keys_under_its_prefix() {
    let (_dir, store) = store();
    store.set("gadgets.a.size", json!(1));
    store.set("gadgets.b.size", json!(2));

    let mut init = SettingsInit::from_store(&store, "gadgets.a.");

    assert_eq!(init.remove("size"), Some(json!(1)));
    assert_eq!(init.remove("gadgets.b.size"), None);
}

#[test]
fn apply_saves_the_file() {
    let (dir, store) = store();

    SettingsInit::from_store(&store, "")
        .ensure("global_shortcut", "CmdOrCtrl+Shift+Space")
        .apply(&store, "");

    let written = std::fs::read_to_string(dir.path().join("settings.json")).expect("saved");
    assert!(written.contains("CmdOrCtrl+Shift+Space"));
}

#[test]
fn gadget_settings_read_only_their_own_namespace() {
    let (_dir, store) = store();
    store.set("gadgets.app-torchsnap-calculator.precision", json!(4));
    store.set("precision", json!(9));
    let settings = GadgetSettings::new(Arc::clone(&store), &gid("app-torchsnap-calculator"));

    assert_eq!(settings.get::<u32>("precision"), Some(4));
    assert_eq!(settings.get_raw("precision"), Some("4".to_string()));
    assert_eq!(settings.get::<u32>("missing"), None);
    assert_eq!(settings.get_raw("missing"), None);
}

#[test]
fn gadget_settings_ignore_a_value_of_the_wrong_type() {
    let (_dir, store) = store();
    store.set("gadgets.app-torchsnap-calculator.precision", json!("four"));
    let settings = GadgetSettings::new(store, &gid("app-torchsnap-calculator"));

    assert_eq!(settings.get::<u32>("precision"), None);
}

#[test]
fn a_seeding_that_cannot_be_saved_logs_a_warning_with_the_cause() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let store: Arc<dyn SettingsStore> =
        Arc::new(FileSettingsStore::open(&path, Durability::Synced).expect("opens"));
    // A directory where the file belongs makes the save fail.
    std::fs::create_dir(&path).expect("mkdir");

    let records = torchsnap_test_support::log_capture::capture(|| {
        SettingsInit::from_store(&store, "gadgets.demo.")
            .ensure("limit", 3)
            .apply(&store, "gadgets.demo.");
    });

    assert_eq!(store.get("gadgets.demo.limit"), Some(json!(3)));
    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .collect();
    assert_eq!(warnings.len(), 1, "{records:?}");
    assert!(
        warnings[0]
            .message
            .starts_with("settings: save the seeded defaults: save the settings to "),
        "{}",
        warnings[0].message
    );
    assert!(
        warnings[0]
            .message
            .contains("move the temporary file into place"),
        "{}",
        warnings[0].message
    );
}

#[test]
fn an_empty_init_holds_what_was_ensured_and_nothing_else() {
    let init = SettingsInit::empty();
    assert!(init.entries().is_empty());

    let init = init
        .ensure("retention_days", 30)
        .ensure("track_images", true);

    assert_eq!(
        init.entries(),
        &HashMap::from([
            ("retention_days".to_owned(), json!(30)),
            ("track_images".to_owned(), json!(true)),
        ])
    );
}
