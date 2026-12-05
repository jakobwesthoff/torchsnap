// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use gpui::TestAppContext;

use torchsnap_ui::keys::host_os;

use super::*;

/// The whole table, built against the test platform.
fn table_of(cx: &mut TestAppContext) -> Vec<KeyBinding> {
    cx.update(|cx| all_bindings(cx))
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

#[gpui::test]
fn every_binding_of_the_table_parses(cx: &mut TestAppContext) {
    // `KeyBinding::new` and `runtime_binding` panic on a keystroke or
    // context they cannot parse, so building the table is the test.
    assert!(table_of(cx).len() > app_bindings().len());
}

#[gpui::test]
fn no_two_bindings_share_a_keystroke_and_context(cx: &mut TestAppContext) {
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    for binding in table_of(cx) {
        let action = binding.action().name().to_owned();
        if let Some(earlier) = seen.insert(key_of(&binding), action.clone()) {
            panic!(
                "{:?} is bound to {earlier} and to {action}",
                key_of(&binding)
            );
        }
    }
}

#[gpui::test]
fn the_table_binds_every_key_of_the_console(cx: &mut TestAppContext) {
    let table: Vec<(String, String)> = table_of(cx).iter().map(key_of).collect();
    for binding in cx.update(|cx| windows::console::bindings(cx)) {
        assert!(
            table.contains(&key_of(&binding)),
            "{} is missing from the table",
            binding.action().name()
        );
    }
}

#[gpui::test]
fn the_table_has_every_key_of_the_text_field_once(cx: &mut TestAppContext) {
    let table: Vec<(String, String)> = table_of(cx).iter().map(key_of).collect();
    for binding in text_field::bindings() {
        let (keystroke, context) = key_of(&binding);
        // Cmd+Backspace and Ctrl+U are bound under another context.
        let expected = if keystroke == unparsed("cmd-backspace") {
            (keystroke, "TextField && !slot_delete".to_owned())
        } else if keystroke == unparsed("ctrl-u") {
            (keystroke, "TextField && !detail_overflow".to_owned())
        } else {
            (keystroke, context)
        };
        let count = table.iter().filter(|key| **key == expected).count();
        assert_eq!(count, 1, "{expected:?} is bound {count} times");
    }
}

#[test]
fn no_text_field_key_is_an_app_key() {
    let app: Vec<String> = app_bindings()
        .iter()
        .map(|binding| key_of(binding).0)
        .collect();
    for binding in text_field_bindings() {
        let keystroke = key_of(&binding).0;
        assert!(
            !app.contains(&keystroke),
            "{keystroke} is bound by the app and by the text field"
        );
    }
}

#[test]
fn the_hide_keys_are_bound_to_the_hide_actions() {
    let names: BTreeMap<String, String> = app_bindings()
        .iter()
        .map(|binding| (key_of(binding).0, binding.action().name().to_owned()))
        .collect();
    assert_eq!(names[&unparsed(HIDE_APP)], "app::HideApp");
    assert_eq!(names[&unparsed(HIDE_OTHERS)], "app::HideOthers");
}

#[test]
fn accelerators_follow_the_tray_menu_notation() {
    assert_eq!(accelerator(QUIT), "CmdOrCtrl+Q");
    assert_eq!(accelerator(OPEN_SETTINGS), "CmdOrCtrl+,");
    assert_eq!(accelerator("cmd-shift-k"), "CmdOrCtrl+Shift+K");
}

#[gpui::test]
fn every_binding_without_a_context_has_a_handler(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(cx);
        for binding in all_bindings(cx)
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
