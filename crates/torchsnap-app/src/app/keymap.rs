// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installs every key binding from the key tables: the `app` keys here,
//! the text field's, and one table per window module.
//!
//! A key the UI shows (the tray's Quit) is read from the table that binds
//! it with `KeyTable::key_of`, so the label cannot drift from the binding.

use gpui::{App, KeyBinding, OperatingSystem};
use torchsnap_ui::key_table::{KeyTable, mac};
use torchsnap_ui_kit::Slot;

use torchsnap_ui::keys::{KeySystem, host_os};
use torchsnap_ui::text::text_field;

use crate::app::actions::{CloseWindow, HideApp, HideOthers, Minimize, OpenSettings, Quit};
use crate::windows;
use crate::windows::launcher::slots;

/// The `app` keys, active in every window: the standard keys every window
/// shares. Escape, Return and the arrows belong to the components and
/// windows that take them.
#[rustfmt::skip]
pub fn app_keys() -> KeyTable {
    KeyTable::new()
        .bind(mac("cmd-q").linux("ctrl-q"), Quit,         None)
        .bind(mac("cmd-w").linux("ctrl-w"), CloseWindow,  None)
        .bind(mac("cmd-m"),                 Minimize,     None)
        .bind(mac("cmd-,").linux("ctrl-,"), OpenSettings, None)
        .bind(mac("cmd-h"),                 HideApp,      None)
        .bind(mac("alt-cmd-h"),             HideOthers,   None)
}

/// The keys of every text field, which each window that shows a field
/// shares: the launcher's search input, the console's filter, the
/// settings pages' fields. The readline keys (Ctrl+A, Ctrl+E, Ctrl+U,
/// Ctrl+K, Ctrl+W) are among them.
///
/// Cmd+Backspace, and Ctrl+Backspace on Linux, belong to the field only
/// while no context on the focus path carries the launcher's `slot_delete`
/// key. GPUI runs bindings before key listeners, so a plain binding would
/// take the key before the launcher's key rule could run the slot.
/// `!slot_delete` holds in every window without that key. Ctrl+U likewise
/// gives way while a launcher view's detail overflows, where it scrolls the
/// detail.
pub fn text_field_keys() -> KeyTable {
    let without_delete_slot = format!("!{}", slots::slot_context_key(Slot::Delete));
    let without_detail_scroll = format!("!{}", windows::launcher::DETAIL_OVERFLOW);
    text_field::keys()
        .narrow::<text_field::DeleteToStart>(text_field::DELETE_TO_START_KEYS, &without_delete_slot)
        .narrow::<text_field::DeleteWordBackward>(
            text_field::DELETE_WORD_LINUX_KEYS,
            &without_delete_slot,
        )
        .narrow::<text_field::DeleteToStart>(text_field::LINE_DISCARD_KEYS, &without_detail_scroll)
}

/// Every binding of the app on `os`, in the order they are installed.
/// Of two bindings with the same keystroke at the same context depth, the
/// one installed later wins, so window keys come after the global ones.
/// `cx` is the platform the bindings made from run-time keystrokes parse
/// against.
fn all_bindings(os: OperatingSystem, cx: &App) -> Vec<KeyBinding> {
    let mut bindings = app_keys().bindings(os);
    bindings.extend(text_field_keys().bindings(os));
    bindings.extend(windows::launcher::bindings(os, cx));
    bindings.extend(windows::console::bindings(os, cx));
    bindings.extend(windows::settings::keys().bindings(os));
    bindings.extend(windows::settings::page_view::view_keys().bindings(os));
    bindings.extend(windows::welcome::keys().bindings(os));
    bindings.extend(windows::update::keys().bindings(os));
    // Escape closes a modal wherever one opens, such as the install
    // review of the settings window.
    bindings.extend(torchsnap_ui::overlay::modal::keys().bindings(os));
    bindings
}

/// Binds every key of `os` and makes `os` the system the hints show keys
/// for ([`KeySystem`]), so a hint names a key that works. Tests bind the
/// macOS keys this way on any host.
pub fn bind(os: OperatingSystem, cx: &mut App) {
    cx.set_global(KeySystem(os));
    cx.bind_keys(all_bindings(os, cx));
}

/// Installs the bindings of `os` and the `app` action handlers.
pub fn install(os: OperatingSystem, cx: &mut App) {
    crate::app::actions::init(cx);
    bind(os, cx);
}

/// Installs the host's bindings and the `app` action handlers.
pub fn init(cx: &mut App) {
    install(host_os(), cx);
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
