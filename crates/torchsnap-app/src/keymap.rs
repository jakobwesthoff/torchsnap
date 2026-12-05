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

use crate::actions::{CloseWindow, Minimize, OpenSettings, Quit};
use crate::windows;

/// The macOS standard keys every window shares. Escape, Return and the
/// arrows belong to the components and windows that take them.
pub const QUIT: &str = "cmd-q";
pub const CLOSE_WINDOW: &str = "cmd-w";
pub const MINIMIZE: &str = "cmd-m";
pub const OPEN_SETTINGS: &str = "cmd-,";

/// The `app` keys, active in every window.
pub fn app_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(QUIT, Quit, None),
        KeyBinding::new(CLOSE_WINDOW, CloseWindow, None),
        KeyBinding::new(MINIMIZE, Minimize, None),
        KeyBinding::new(OPEN_SETTINGS, OpenSettings, None),
    ]
}

/// Every binding of the app, in the order they are installed. A binding
/// installed later wins over an earlier one with the same keystroke, so
/// window keys come after the global ones.
pub fn all_bindings() -> Vec<KeyBinding> {
    let mut bindings = app_bindings();
    bindings.extend(windows::launcher::bindings());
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
    fn accelerators_follow_the_tray_menu_notation() {
        assert_eq!(accelerator(QUIT), "CmdOrCtrl+Q");
        assert_eq!(accelerator(OPEN_SETTINGS), "CmdOrCtrl+,");
        assert_eq!(accelerator("cmd-shift-k"), "CmdOrCtrl+Shift+K");
    }

    #[gpui::test]
    fn every_app_binding_has_a_handler(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(cx);
            for binding in app_bindings() {
                assert!(
                    cx.is_action_available(binding.action()),
                    "{} has no handler",
                    binding.action().name()
                );
            }
        });
    }
}
