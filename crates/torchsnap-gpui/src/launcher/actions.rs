// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's actions, their key bindings and their handlers
//! (`useKeyboardNavigation.ts`, `actionSlots.ts`).

use gpui::{App, Context, KeyBinding, Window, actions};

use super::Launcher;
use crate::results::PAGE_SIZE;
use crate::shell;

actions!(
    launcher,
    [
        SelectNext,
        SelectPrevious,
        PageDown,
        PageUp,
        RunPrimary,
        RunSecondary,
        RunCopy,
        RunReveal,
        RunDelete,
        RunOpenSettings,
        Cancel,
        TrapTab,
    ]
);

pub(super) const LAUNCHER_CONTEXT: &str = "Launcher";

/// Binds the launcher's keys. Slot keys other than Enter require the
/// selected entry to fill the slot (its context key), so an empty slot
/// leaves its key to the search input.
pub fn bind_keys(cx: &mut App) {
    crate::search_input::bind_keys(cx);
    let ctx = Some(LAUNCHER_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, ctx),
        KeyBinding::new("up", SelectPrevious, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("enter", RunPrimary, ctx),
        KeyBinding::new(
            "cmd-enter",
            RunSecondary,
            Some("Launcher && slot_secondary"),
        ),
        KeyBinding::new("cmd-c", RunCopy, Some("Launcher && slot_copy")),
        KeyBinding::new("cmd-shift-r", RunReveal, Some("Launcher && slot_reveal")),
        KeyBinding::new("cmd-backspace", RunDelete, Some("Launcher && slot_delete")),
        KeyBinding::new(
            "cmd-,",
            RunOpenSettings,
            Some("Launcher && slot_open_settings"),
        ),
        KeyBinding::new("escape", Cancel, ctx),
        // Focus trap: Tab does nothing, so focus never leaves the input.
        KeyBinding::new("tab", TrapTab, ctx),
        KeyBinding::new("shift-tab", TrapTab, ctx),
    ]);
}

impl Launcher {
    pub(super) fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(1, cx);
    }

    pub(super) fn select_previous(
        &mut self,
        _: &SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_selection(-1, cx);
    }

    pub(super) fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(PAGE_SIZE as isize, cx);
    }

    pub(super) fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(-(PAGE_SIZE as isize), cx);
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.list.move_by(delta, self.results.len());
        cx.notify();
    }

    pub(super) fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            cx.defer(shell::dismiss);
        } else {
            self.input.update(cx, |input, cx| input.clear(window, cx));
        }
    }

    pub(super) fn trap_tab(&mut self, _: &TrapTab, _: &mut Window, _: &mut Context<Self>) {}
}
