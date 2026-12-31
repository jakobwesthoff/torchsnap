// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's shortcuts.

use super::super::*;
use super::support::*;

const TWO_SHORTCUTS: &str = "[shortcuts]\n\
        open-history = { label = \"Open History\", default = \"CmdOrCtrl+Shift+H\" }\n\
        quick-add = { label = \"Quick Add\", default = \"Alt+Q\" }\n";

/// The id of the press the shortcut fixture's guest saw last.
fn last_press_seen_by_guest(bridge: &WasmGadgetBridge) -> serde_json::Value {
    let reply = bridge
        .current_instance()
        .expect("the gadget runs")
        .probe("last", "")
        .expect("the call does not trap")
        .expect("the fixture answers `last`");
    serde_json::from_str(&reply).expect("the fixture answers JSON")
}

// =========================================================
// Shortcuts
// =========================================================

#[test]
fn shortcuts_come_from_the_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest_extra(TWO_SHORTCUTS, tmp.path());

    let mut shortcuts = Gadget::shortcuts(&bridge);
    shortcuts.sort_by(|a, b| a.id.cmp(&b.id));
    let summary: Vec<_> = shortcuts
        .iter()
        .map(|s| (&*s.id, &*s.label, &*s.default_shortcut, &*s.settings_key))
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "open-history",
                "Open History",
                "CmdOrCtrl+Shift+H",
                "shortcut.open-history"
            ),
            ("quick-add", "Quick Add", "Alt+Q", "shortcut.quick-add"),
        ]
    );
}

#[test]
fn a_manifest_without_shortcuts_declares_none() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(Gadget::shortcuts(&bridge).is_empty());
}

#[test]
fn shortcut_defaults_are_stored_under_the_keys_settings_pages_use() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest_extra(TWO_SHORTCUTS, tmp.path());

    let store: Arc<dyn torchsnap_base::settings::SettingsStore> = Arc::new(
        torchsnap_base::settings::FileSettingsStore::open(
            tmp.path().join("settings.json"),
            torchsnap_base::settings::Durability::Synced,
        )
        .expect("opens settings"),
    );
    let prefix = "gadgets.minimal-gadget.";
    let init = SettingsInit::from_store(&store, prefix);
    Gadget::initialize_settings(&bridge, init).apply(&store, prefix);

    assert_eq!(
        store.get("gadgets.minimal-gadget.shortcut.open-history"),
        Some(serde_json::json!("CmdOrCtrl+Shift+H"))
    );
    assert_eq!(
        store.get("gadgets.minimal-gadget.shortcut.quick-add"),
        Some(serde_json::json!("Alt+Q"))
    );
}

#[test]
fn setting_defaults_of_the_manifest_are_stored_under_the_gadgets_keys() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest_extra(
        "[settings]\nretention_days = 30\nbring_to_front = true\n",
        tmp.path(),
    );

    let store: Arc<dyn torchsnap_base::settings::SettingsStore> = Arc::new(
        torchsnap_base::settings::FileSettingsStore::open(
            tmp.path().join("settings.json"),
            torchsnap_base::settings::Durability::Unsynced,
        )
        .expect("opens settings"),
    );
    let prefix = "gadgets.minimal-gadget.";
    let init = SettingsInit::from_store(&store, prefix);
    Gadget::initialize_settings(&bridge, init).apply(&store, prefix);

    assert_eq!(
        store.get("gadgets.minimal-gadget.retention_days"),
        Some(serde_json::json!(30))
    );
    assert_eq!(
        store.get("gadgets.minimal-gadget.bring_to_front"),
        Some(serde_json::json!(true))
    );
}

#[test]
fn a_shortcut_press_reaches_the_gadget_and_returns_its_outcome() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    assert_eq!(last_press_seen_by_guest(&bridge), "none");

    let outcome =
        Gadget::handle_shortcut(&bridge, "open-history", None).expect("the press is delivered");

    assert_eq!(outcome, ActionOutcome::open_settings());
    assert_eq!(last_press_seen_by_guest(&bridge), "open-history");
}

#[test]
fn a_press_the_gadget_answers_with_nothing_returns_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");

    let outcome =
        Gadget::handle_shortcut(&bridge, "quick-add", None).expect("the press is delivered");

    assert_eq!(outcome, ActionOutcome::none());
    assert_eq!(last_press_seen_by_guest(&bridge), "quick-add");
}

#[test]
fn a_gadget_error_on_a_press_is_returned() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");

    let error = Gadget::handle_shortcut(&bridge, "refuse", None)
        .expect_err("the guest refuses this shortcut");

    assert!(format!("{error:#}").contains("refused"), "{error:#}");
}

#[test]
fn a_press_on_a_disabled_gadget_is_an_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");

    assert!(Gadget::handle_shortcut(&bridge, "open-history", None).is_err());
}
