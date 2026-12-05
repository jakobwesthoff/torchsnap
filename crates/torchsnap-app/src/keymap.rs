// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installs every key binding from the one table of `bindings()`
//! functions: the `app` keys here, and one function per window module.
//!
//! A key the UI shows (the tray's Quit, the launcher's footer) is drawn
//! from the constants and tables that bind it, so the label cannot drift
//! from the binding.

use gpui::{App, KeyBinding};

use torchsnap_ui::text::text_field;

use crate::actions::{CloseWindow, HideApp, HideOthers, Minimize, OpenSettings, Quit};
use crate::ports::launcher::ActionSlot;
use crate::shared::launcher_parts::slots;
use crate::windows;

/// The macOS standard keys every window shares. Escape, Return and the
/// arrows belong to the components and windows that take them.
pub const QUIT: &str = "cmd-q";
pub const CLOSE_WINDOW: &str = "cmd-w";
pub const MINIMIZE: &str = "cmd-m";
pub const OPEN_SETTINGS: &str = "cmd-,";
pub const HIDE_APP: &str = "cmd-h";
pub const HIDE_OTHERS: &str = "alt-cmd-h";

/// The `app` keys, active in every window.
pub fn app_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(QUIT, Quit, None),
        KeyBinding::new(CLOSE_WINDOW, CloseWindow, None),
        KeyBinding::new(MINIMIZE, Minimize, None),
        KeyBinding::new(OPEN_SETTINGS, OpenSettings, None),
        KeyBinding::new(HIDE_APP, HideApp, None),
        KeyBinding::new(HIDE_OTHERS, HideOthers, None),
    ]
}

/// The keys of every text field, which each window that shows a field
/// shares: the launcher's search input, the console's filter, the
/// settings pages' fields. The readline keys (Ctrl+A, Ctrl+E, Ctrl+U,
/// Ctrl+K, Ctrl+W) are among them.
///
/// Cmd+Backspace belongs to the field only while no context on the focus
/// path carries the launcher's `slot_delete` key. The field's context is
/// deeper than the launcher's, so a plain binding would win over the
/// slot's. `!slot_delete` holds in every window without that key.
pub fn text_field_bindings() -> Vec<KeyBinding> {
    let without_delete_slot = format!(
        "{} && !{}",
        text_field::CONTEXT,
        slots::slot_context_key(ActionSlot::Delete)
    );
    // While a launcher view's detail overflows, Ctrl+U scrolls it.
    let without_detail_scroll = format!(
        "{} && !{}",
        text_field::CONTEXT,
        crate::windows::launcher::DETAIL_OVERFLOW
    );
    text_field::bindings()
        .into_iter()
        .map(
            |binding| match binding.keystrokes()[0].inner().unparse().as_str() {
                "cmd-backspace" => KeyBinding::new(
                    "cmd-backspace",
                    text_field::DeleteToStart,
                    Some(&without_delete_slot),
                ),
                "ctrl-u" => KeyBinding::new(
                    "ctrl-u",
                    text_field::DeleteToStart,
                    Some(&without_detail_scroll),
                ),
                _ => binding,
            },
        )
        .collect()
}

/// Every binding of the app, in the order they are installed. A binding
/// installed later wins over an earlier one with the same keystroke, so
/// window keys come after the global ones.
pub fn all_bindings() -> Vec<KeyBinding> {
    let mut bindings = app_bindings();
    bindings.extend(text_field_bindings());
    bindings.extend(windows::launcher::bindings());
    bindings.extend(windows::console::bindings());
    bindings.extend(windows::settings::bindings());
    bindings.extend(windows::welcome::bindings());
    bindings.extend(windows::update::bindings());
    // Escape closes a modal wherever one opens, such as the install
    // review of the settings window.
    bindings.extend(torchsnap_ui::overlay::modal::bindings());
    bindings
}

/// Installs the bindings and the `app` action handlers.
pub fn init(cx: &mut App) {
    crate::actions::init(cx);
    cx.bind_keys(all_bindings());
}

/// A GPUI keystroke such as `cmd-q` as the accelerator string the
/// platform's menus take (`CmdOrCtrl+Q`).
pub fn accelerator(keystroke: &str) -> String {
    let mut parts: Vec<&str> = keystroke.split('-').collect();
    let key = parts.pop().unwrap_or_default();
    let mut accelerator = String::new();
    for modifier in parts {
        accelerator.push_str(match modifier {
            "cmd" => "CmdOrCtrl",
            "ctrl" => "Ctrl",
            "alt" => "Alt",
            "shift" => "Shift",
            other => other,
        });
        accelerator.push('+');
    }
    accelerator.push_str(&key.to_uppercase());
    accelerator
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use gpui::TestAppContext;

    use super::*;

    /// A binding's identity for conflicts: its keystrokes and context.
    fn key_of(binding: &KeyBinding) -> (String, String) {
        let keystrokes: Vec<String> = binding
            .keystrokes()
            .iter()
            .map(|keystroke| keystroke.inner().unparse())
            .collect();
        let context = binding
            .predicate()
            .map(|predicate| predicate.to_string())
            .unwrap_or_default();
        (keystrokes.join(" "), context)
    }

    #[test]
    fn every_binding_of_the_table_parses() {
        // `KeyBinding::new` panics on a keystroke or context it cannot
        // parse, so building the table is the test.
        assert!(all_bindings().len() > app_bindings().len());
    }

    #[test]
    fn no_two_bindings_share_a_keystroke_and_context() {
        let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
        for binding in all_bindings() {
            let action = binding.action().name().to_owned();
            if let Some(earlier) = seen.insert(key_of(&binding), action.clone()) {
                panic!(
                    "{:?} is bound to {earlier} and to {action}",
                    key_of(&binding)
                );
            }
        }
    }

    #[test]
    fn the_table_binds_every_key_of_the_console() {
        let table: Vec<(String, String)> = all_bindings().iter().map(key_of).collect();
        for binding in windows::console::bindings() {
            assert!(
                table.contains(&key_of(&binding)),
                "{} is missing from the table",
                binding.action().name()
            );
        }
    }

    #[test]
    fn the_table_has_every_key_of_the_text_field_once() {
        let table: Vec<(String, String)> = all_bindings().iter().map(key_of).collect();
        for binding in text_field::bindings() {
            let (keystroke, context) = key_of(&binding);
            // Cmd+Backspace and Ctrl+U are bound under another context.
            let expected = match keystroke.as_str() {
                "cmd-backspace" => (keystroke, "TextField && !slot_delete".to_owned()),
                "ctrl-u" => (keystroke, "TextField && !detail_overflow".to_owned()),
                _ => (keystroke, context),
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
        assert_eq!(names[HIDE_APP], "app::HideApp");
        assert_eq!(names[HIDE_OTHERS], "app::HideOthers");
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
            for binding in all_bindings()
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
}
