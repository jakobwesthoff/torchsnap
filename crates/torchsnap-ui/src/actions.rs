// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ui` actions every window shares.
//!
//! GPUI binds neither Tab nor Shift+Tab, so each window root installs
//! [`focus_keys`] in its key context and handles [`FocusNext`] and
//! [`FocusPrev`] with [`move_focus`], which [`FocusCycling::focus_cycling`] registers. A control becomes a tab stop through
//! its focus handle (`cx.focus_handle().tab_stop(true)`). `Confirm` and
//! `Cancel` are bound by the components that take them (a modal, a
//! select).

use gpui::{App, Context, FocusHandle, InteractiveElement, Subscription, Window, actions};

use crate::key_table::{KeyTable, all};

actions!(
    ui,
    [
        /// Moves focus to the next tab stop.
        FocusNext,
        /// Moves focus to the previous tab stop.
        FocusPrev,
        /// Activates the focused control's primary action.
        Confirm,
        /// Dismisses the focused popover or modal.
        Cancel,
    ]
);

/// Tab and Shift+Tab for a window root whose key context is `context`.
#[rustfmt::skip]
pub fn focus_keys(context: &str) -> KeyTable {
    KeyTable::new()
        .bind(all("tab"),       FocusNext, Some(context))
        .bind(all("shift-tab"), FocusPrev, Some(context))
}

/// The handler a window root registers for both focus actions.
pub fn move_focus(forward: bool, window: &mut Window, cx: &mut App) {
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
}

/// Handles both focus actions on a window root with [`move_focus`]. The
/// root carries the key context [`focus_keys`] was made for.
pub trait FocusCycling: InteractiveElement + Sized {
    #[must_use]
    fn focus_cycling<T: 'static>(self, cx: &mut Context<T>) -> Self {
        self.on_action(cx.listener(|_, _: &FocusNext, window, cx| move_focus(true, window, cx)))
            .on_action(cx.listener(|_, _: &FocusPrev, window, cx| move_focus(false, window, cx)))
    }
}

impl<E: InteractiveElement> FocusCycling for E {}

/// Gives focus back to the window when the focused element leaves the
/// frame, so that the window's keys keep working. `root` is the handle
/// the window root tracks, under its key context.
///
/// Focus goes to the closest ancestor of the lost element that is still
/// drawn, which is `root` at the latest. It moves only when focus was
/// lost: a text field, a popover or a dialog that holds focus is not
/// touched. The returned subscription lives as long as the window root
/// keeps it.
pub fn keep_focus<T: 'static>(
    root: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Subscription {
    let root = root.clone();
    cx.on_focus_lost(window, move |_, window, cx| {
        let target = window
            .focus_lost_restore_target(cx)
            .unwrap_or_else(|| root.clone());
        window.focus(&target, cx);
        // GPUI does not draw a frame for a focus move made while it
        // reports a loss, so nothing would show or announce the new focus
        // until the next unrelated redraw.
        window.defer(cx, |window, _| window.refresh());
    })
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
