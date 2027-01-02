// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use gpui::OperatingSystem::{Linux, Mac};
use gpui::TestAppContext;

use torchsnap_ui::keys::host_os;

use super::*;

/// The systems whose keys the tables hold. Every test of the tables
/// walks all of them, whatever the host.
const SYSTEMS: [OperatingSystem; 2] = [Mac, Linux];

/// The whole table for `os`, built against the test platform.
fn table_of(os: OperatingSystem, cx: &mut TestAppContext) -> Vec<KeyBinding> {
    cx.update(|cx| all_bindings(os, cx))
}

/// A binding's identity for conflicts: its keystrokes and context.
fn key_of(binding: &KeyBinding) -> (String, String) {
    let keystrokes: Vec<String> = binding
        .keystrokes()
        .iter()
        .map(|keystroke| keystroke.inner().unparse(host_os()))
        .collect();
    let context = binding
        .predicate()
        .map(|predicate| predicate.to_string())
        .unwrap_or_default();
    (keystrokes.join(" "), context)
}

/// `keys` as `key_of` writes a keystroke.
fn unparsed(keys: &'static str) -> String {
    gpui::Keystroke::parse(keys)
        .expect("the test names a valid keystroke")
        .unparse(host_os())
}

#[gpui::test]
fn every_binding_of_the_table_parses_on_every_system(cx: &mut TestAppContext) {
    for os in SYSTEMS {
        // `KeyBinding::new` and `runtime_binding` panic on a keystroke or
        // context they cannot parse, so building the table is the test.
        assert!(table_of(os, cx).len() > app_keys().bindings(os).len());
    }
}

#[gpui::test]
fn no_two_bindings_share_a_keystroke_and_context_on_any_system(cx: &mut TestAppContext) {
    for os in SYSTEMS {
        let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
        for binding in table_of(os, cx) {
            let action = binding.action().name().to_owned();
            if let Some(earlier) = seen.insert(key_of(&binding), action.clone()) {
                panic!(
                    "{:?} is bound to {earlier} and to {action} on {os:?}",
                    key_of(&binding)
                );
            }
        }
    }
}

#[test]
fn the_keys_the_ui_shows_exist_on_every_system() {
    assert_eq!(app_keys().key_of::<Quit>(Mac), Some("cmd-q"));
    assert_eq!(app_keys().key_of::<OpenSettings>(Mac), Some("cmd-,"));
    assert_eq!(app_keys().key_of::<Quit>(Linux), Some("ctrl-q"));
    assert_eq!(app_keys().key_of::<OpenSettings>(Linux), Some("ctrl-,"));
}

/// Minimize and the hide keys are macOS only.
#[test]
fn the_window_keys_on_linux_hold_ctrl() {
    let names: BTreeMap<String, String> = app_keys()
        .bindings(Linux)
        .iter()
        .map(|binding| {
            (
                binding.keystrokes()[0].inner().unparse(Linux),
                binding.action().name().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        names,
        BTreeMap::from([
            ("ctrl-q".to_owned(), "app::Quit".to_owned()),
            ("ctrl-w".to_owned(), "app::CloseWindow".to_owned()),
            ("ctrl-,".to_owned(), "app::OpenSettings".to_owned()),
        ])
    );
}

#[gpui::test]
fn the_table_binds_every_key_of_the_console_on_every_system(cx: &mut TestAppContext) {
    for os in SYSTEMS {
        let table: Vec<(String, String)> = table_of(os, cx).iter().map(key_of).collect();
        for binding in cx.update(|cx| windows::console::bindings(os, cx)) {
            assert!(
                table.contains(&key_of(&binding)),
                "{} is missing from the table on {os:?}",
                binding.action().name()
            );
        }
    }
}

#[gpui::test]
fn the_table_has_every_key_of_the_text_field_once_on_every_system(cx: &mut TestAppContext) {
    for os in SYSTEMS {
        let table: Vec<(String, String)> = table_of(os, cx).iter().map(key_of).collect();
        for binding in text_field::keys().bindings(os) {
            let (keystroke, context) = key_of(&binding);
            // Cmd+Backspace, Ctrl+Backspace on Linux and Ctrl+U are bound
            // under another context.
            let delete_slot_key = match os {
                Mac => unparsed("cmd-backspace"),
                _ => unparsed("ctrl-backspace"),
            };
            let expected = if keystroke == delete_slot_key {
                (keystroke, "TextField && !slot_delete".to_owned())
            } else if keystroke == unparsed("ctrl-u") {
                (keystroke, "TextField && !detail_overflow".to_owned())
            } else {
                (keystroke, context)
            };
            let count = table.iter().filter(|key| **key == expected).count();
            assert_eq!(count, 1, "{expected:?} is bound {count} times on {os:?}");
        }
    }
}

#[test]
fn no_text_field_key_is_an_app_key_on_any_system() {
    for os in SYSTEMS {
        let app: Vec<String> = app_keys()
            .bindings(os)
            .iter()
            .map(|binding| key_of(binding).0)
            .collect();
        for binding in text_field_keys().bindings(os) {
            let keystroke = key_of(&binding).0;
            assert!(
                !app.contains(&keystroke),
                "{keystroke} is bound by the app and by the text field on {os:?}"
            );
        }
    }
}

#[test]
fn the_hide_keys_are_bound_to_the_hide_actions() {
    let names: BTreeMap<String, String> = app_keys()
        .bindings(Mac)
        .iter()
        .map(|binding| (key_of(binding).0, binding.action().name().to_owned()))
        .collect();
    assert_eq!(names[&unparsed("cmd-h")], "app::HideApp");
    assert_eq!(names[&unparsed("alt-cmd-h")], "app::HideOthers");
}

#[test]
fn accelerators_follow_the_tray_menu_notation() {
    let quit = app_keys()
        .key_of::<Quit>(Mac)
        .expect("Quit has a macOS key");
    let settings = app_keys()
        .key_of::<OpenSettings>(Mac)
        .expect("OpenSettings has a macOS key");
    assert_eq!(accelerator(quit), "CmdOrCtrl+Q");
    assert_eq!(accelerator(settings), "CmdOrCtrl+,");
    assert_eq!(accelerator("cmd-shift-k"), "CmdOrCtrl+Shift+K");
}

#[test]
fn the_tray_quit_accelerator_on_linux_holds_ctrl() {
    let quit = app_keys()
        .key_of::<Quit>(Linux)
        .expect("Quit has a Linux key");
    assert_eq!(accelerator(quit), "Ctrl+Q");
}

#[gpui::test]
fn every_binding_without_a_context_has_a_handler(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(cx);
        for binding in all_bindings(Mac, cx)
            .into_iter()
            .filter(|binding| binding.predicate().is_none())
        {
            assert!(
                cx.is_action_available(binding.action()),
                "{} has no handler",
                binding.action().name()
            );
        }
    });
}
