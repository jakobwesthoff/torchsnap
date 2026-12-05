// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When the welcome window opens at start.
//!
//! TODO: WW fills this module.

use gpui::{App, Global};

/// Opens the welcome window when its revision was not seen yet.
pub fn maybe_open(_cx: &mut App) {}

/// Decides whether the welcome window takes a press of the launcher
/// shortcut. It does on its last page, where the press finishes the
/// welcome and the launcher stays as it is.
type ShortcutTaker = Box<dyn Fn(&mut App) -> bool>;

struct ShortcutHook(ShortcutTaker);

impl Global for ShortcutHook {}

/// Installs `taker` as the welcome's answer to a launcher shortcut press.
/// WW calls this with the window's state; until then nobody takes it.
pub fn take_launcher_shortcut_with(taker: impl Fn(&mut App) -> bool + 'static, cx: &mut App) {
    cx.set_global(ShortcutHook(Box::new(taker)));
}

/// Whether the welcome took the press of the launcher shortcut. The host
/// services ask before they toggle the launcher.
pub fn launcher_shortcut_pressed(cx: &mut App) -> bool {
    if !cx.has_global::<ShortcutHook>() {
        return false;
    }
    // The hook is taken out for the call, so it can open windows without
    // borrowing the global it lives in.
    let ShortcutHook(taker) = cx.remove_global::<ShortcutHook>();
    let taken = taker(cx);
    cx.set_global(ShortcutHook(taker));
    taken
}
