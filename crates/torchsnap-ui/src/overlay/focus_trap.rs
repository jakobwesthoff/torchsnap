// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FocusTrap`: keeps Tab and Shift+Tab inside one container.
//!
//! GPUI's tab order spans the whole window and wraps around at its ends,
//! and it exposes no way to ask for the tab stops of a subtree. The trap
//! therefore lets the window move focus and then checks where it landed.
//! A step that left the container is redone from inside it: GPUI documents
//! "focus the container, then `focus_next`" as the way to reach the first
//! tab stop of a tab group, and walking forward from there until focus
//! would leave finds the last one.
//!
//! The trap handles [`FocusNext`] and [`FocusPrev`] on the container
//! itself, so it only sees the keys while focus is inside. A window that
//! opens a trap has to move focus in ([`FocusTrap::focus_first`]) and the
//! trap keeps it there.

use gpui::{App, FocusHandle, InteractiveElement, Window};

use crate::actions::{FocusNext, FocusPrev};

/// The most tab stops the search for the last one visits. A modal holds a
/// handful of controls, so reaching the bound means the walk is looping.
const MAX_STOPS: usize = 256;

#[derive(Clone)]
pub struct FocusTrap {
    handle: FocusHandle,
}

impl FocusTrap {
    /// A trap whose container is not a tab stop of its own, so Tab never
    /// lands on the container, only on the controls inside it.
    pub fn new(cx: &App) -> Self {
        Self {
            handle: cx.focus_handle().tab_stop(false),
        }
    }

    /// The container's focus handle. Focus inside the container makes
    /// `contains_focused` true on it.
    pub fn handle(&self) -> &FocusHandle {
        &self.handle
    }

    /// Makes `container` the trap's container: it tracks the handle and
    /// forms a tab group so its controls stay together in the tab order.
    /// The owner steps the trap itself ([`FocusTrap::step`]); see
    /// [`FocusTrap::attach`] for a container that handles the keys.
    pub fn contain<E: InteractiveElement>(&self, container: E) -> E {
        container.track_focus(&self.handle).tab_group()
    }

    /// Makes `container` the trap's container ([`FocusTrap::contain`]) and
    /// handles Tab and Shift+Tab on it.
    pub fn attach<E: InteractiveElement>(&self, container: E) -> E {
        let forward = self.clone();
        let backward = self.clone();
        self.contain(container)
            .on_action(move |_: &FocusNext, window, cx| forward.step(true, window, cx))
            .on_action(move |_: &FocusPrev, window, cx| backward.step(false, window, cx))
    }

    /// Moves focus to the first tab stop inside the container, or to the
    /// container itself if it holds none.
    pub fn focus_first(&self, window: &mut Window, cx: &mut App) {
        self.handle.focus(window, cx);
        window.focus_next(cx);
        // With no tab stop inside, `focus_next` went past the container.
        if !self.handle.contains_focused(window, cx) {
            self.handle.focus(window, cx);
        }
    }

    /// Moves focus one tab stop forward or back, wrapping at the
    /// container's ends instead of leaving it.
    pub fn step(&self, forward: bool, window: &mut Window, cx: &mut App) {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if self.handle.contains_focused(window, cx) {
            return;
        }
        if forward {
            self.focus_first(window, cx);
        } else {
            self.focus_last(window, cx);
        }
    }

    fn focus_last(&self, window: &mut Window, cx: &mut App) {
        self.handle.focus(window, cx);
        let mut last = self.handle.clone();
        for _ in 0..MAX_STOPS {
            window.focus_next(cx);
            let Some(now) = window.focused(cx) else { break };
            // Stepping out of the container, or around to where the walk
            // started, ends it with `last` as the final tab stop.
            if now == self.handle || now == last || !self.handle.contains_focused(window, cx) {
                break;
            }
            last = now;
        }
        last.focus(window, cx);
    }
}

#[cfg(test)]
#[path = "focus_trap_tests.rs"]
mod tests;
