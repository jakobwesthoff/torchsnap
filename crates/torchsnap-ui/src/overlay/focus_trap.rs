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

    /// Makes `container` the trap's container: it tracks the handle,
    /// forms a tab group so its controls stay together in the tab order,
    /// and handles Tab and Shift+Tab.
    pub fn attach<E: InteractiveElement>(&self, container: E) -> E {
        let forward = self.clone();
        let backward = self.clone();
        container
            .track_focus(&self.handle)
            .tab_group()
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
mod tests {
    use gpui::{
        Context, FocusHandle, IntoElement, ParentElement, Render, TestAppContext,
        VisualTestContext, div,
    };

    use super::*;
    use crate::actions::{focus_bindings, move_focus};

    /// A window root like the app's: Tab moves through the whole window,
    /// with a trap around the middle fields.
    struct Probe {
        trap: FocusTrap,
        before: FocusHandle,
        inside: Vec<FocusHandle>,
        after: FocusHandle,
    }

    impl Probe {
        fn new(inside: usize, cx: &mut Context<Self>) -> Self {
            let stop = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
            Self {
                trap: FocusTrap::new(cx),
                before: stop(cx),
                inside: (0..inside).map(|_| stop(cx)).collect(),
                after: stop(cx),
            }
        }
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let fields = self
                .inside
                .iter()
                .enumerate()
                .fold(div().id("trap"), |trap, (index, handle)| {
                    trap.child(div().id(("inside", index)).track_focus(handle))
                });
            div()
                .key_context("Probe")
                .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
                .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
                .child(div().id("before").track_focus(&self.before))
                .child(self.trap.attach(fields))
                .child(div().id("after").track_focus(&self.after))
        }
    }

    fn open(
        cx: &mut TestAppContext,
        inside: usize,
    ) -> (gpui::Entity<Probe>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(focus_bindings("Probe")));
        let (view, cx) = cx.add_window_view(|_, cx| Probe::new(inside, cx));
        // The tab order is collected while a frame paints.
        cx.run_until_parked();
        (view, cx)
    }

    fn focused(cx: &mut VisualTestContext, handle: &FocusHandle) -> bool {
        cx.update(|window, _| handle.is_focused(window))
    }

    #[gpui::test]
    fn tab_inside_the_trap_moves_to_the_next_control(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 3);
        let inside = view.read_with(cx, |view, _| view.inside.clone());
        cx.update(|window, cx| window.focus(&inside[0], cx));
        cx.simulate_keystrokes("tab");
        assert!(
            focused(cx, &inside[1]),
            "tab from the first reaches the second"
        );
        cx.simulate_keystrokes("shift-tab");
        assert!(focused(cx, &inside[0]), "shift-tab goes back");
    }

    #[gpui::test]
    fn tab_from_the_last_control_wraps_to_the_first(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 3);
        let (inside, after) =
            view.read_with(cx, |view, _| (view.inside.clone(), view.after.clone()));
        cx.update(|window, cx| window.focus(&inside[2], cx));
        cx.simulate_keystrokes("tab");
        assert!(focused(cx, &inside[0]), "focus wraps to the first control");
        assert!(!focused(cx, &after), "focus does not leave the trap");
    }

    #[gpui::test]
    fn shift_tab_from_the_first_control_wraps_to_the_last(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 3);
        let (inside, before) =
            view.read_with(cx, |view, _| (view.inside.clone(), view.before.clone()));
        cx.update(|window, cx| window.focus(&inside[0], cx));
        cx.simulate_keystrokes("shift-tab");
        assert!(focused(cx, &inside[2]), "focus wraps to the last control");
        assert!(!focused(cx, &before), "focus does not leave the trap");
    }

    #[gpui::test]
    fn a_trap_around_one_control_keeps_focus_on_it(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 1);
        let inside = view.read_with(cx, |view, _| view.inside.clone());
        cx.update(|window, cx| window.focus(&inside[0], cx));
        cx.simulate_keystrokes("tab");
        assert!(focused(cx, &inside[0]));
        cx.simulate_keystrokes("shift-tab");
        assert!(focused(cx, &inside[0]));
    }

    #[gpui::test]
    fn a_trap_without_controls_keeps_focus_on_its_container(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 0);
        let trap = view.read_with(cx, |view, _| view.trap.clone());
        cx.update(|window, cx| window.focus(trap.handle(), cx));
        cx.simulate_keystrokes("tab");
        assert!(focused(cx, trap.handle()));
        cx.simulate_keystrokes("shift-tab");
        assert!(focused(cx, trap.handle()));
    }

    #[gpui::test]
    fn focus_first_reaches_the_first_control_from_outside(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 3);
        let (trap, inside, after) = view.read_with(cx, |view, _| {
            (view.trap.clone(), view.inside.clone(), view.after.clone())
        });
        cx.update(|window, cx| window.focus(&after, cx));
        cx.update(|window, cx| trap.focus_first(window, cx));
        assert!(focused(cx, &inside[0]));
    }

    #[gpui::test]
    fn focus_first_on_an_empty_trap_focuses_the_container(cx: &mut TestAppContext) {
        let (view, cx) = open(cx, 0);
        let (trap, after) = view.read_with(cx, |view, _| (view.trap.clone(), view.after.clone()));
        cx.update(|window, cx| window.focus(&after, cx));
        cx.update(|window, cx| trap.focus_first(window, cx));
        assert!(focused(cx, trap.handle()));
    }
}
