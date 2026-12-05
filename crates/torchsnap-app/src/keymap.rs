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
use torchsnap_ui_kit::Slot;

use torchsnap_ui::keys::host_os;
use torchsnap_ui::text::text_field;

use crate::actions::{CloseWindow, HideApp, HideOthers, Minimize, OpenSettings, Quit};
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
/// path carries the launcher's `slot_delete` key. GPUI runs bindings before
/// key listeners, so a plain binding would take the key before the
/// launcher's key rule could run the slot. `!slot_delete` holds in every
/// window without that key.
pub fn text_field_bindings() -> Vec<KeyBinding> {
    let without_delete_slot = format!(
        "{} && !{}",
        text_field::CONTEXT,
        slots::slot_context_key(Slot::Delete)
    );
    // While a launcher view's detail overflows, Ctrl+U scrolls it.
    let without_detail_scroll = format!(
        "{} && !{}",
        text_field::CONTEXT,
        crate::windows::launcher::DETAIL_OVERFLOW
    );
    // GPUI writes the platform modifier as `cmd` on macOS and as `super`
    // on Linux, so the field's keys are matched in its own notation.
    let delete_to_start = unparsed("cmd-backspace");
    let scroll_or_delete = unparsed("ctrl-u");
    text_field::bindings()
        .into_iter()
        .map(|binding| {
            let keys = binding.keystrokes()[0].inner().unparse(host_os());
            if keys == delete_to_start {
                KeyBinding::new(
                    "cmd-backspace",
                    text_field::DeleteToStart,
                    Some(&without_delete_slot),
                )
            } else if keys == scroll_or_delete {
                KeyBinding::new(
                    "ctrl-u",
                    text_field::DeleteToStart,
                    Some(&without_detail_scroll),
                )
            } else {
                binding
            }
        })
        .collect()
}

/// `keys` as GPUI writes them back on this platform.
pub(crate) fn unparsed(keys: &str) -> String {
    gpui::Keystroke::parse_with_os(keys, host_os())
        .expect("the app's own keystrokes parse")
        .unparse(host_os())
}

/// Every binding of the app, in the order they are installed. A binding
/// installed later wins over an earlier one with the same keystroke, so
/// window keys come after the global ones. `cx` is the platform the
/// bindings made from run-time keystrokes parse against.
pub fn all_bindings(cx: &App) -> Vec<KeyBinding> {
    let mut bindings = app_bindings();
    bindings.extend(text_field_bindings());
    bindings.extend(windows::launcher::bindings(cx));
    bindings.extend(windows::console::bindings(cx));
    bindings.extend(windows::settings::bindings());
    bindings.extend(windows::settings::page_view::view_bindings());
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
    cx.bind_keys(all_bindings(cx));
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
#[path = "keymap_tests.rs"]
mod tests;
