// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, TestAppContext, VisualTestContext, div,
};

use super::*;
use crate::controls::testing::Count;

/// A window root with two tab stops and the focus bindings.
struct TwoFields {
    first: FocusHandle,
    second: FocusHandle,
}

impl Render for TwoFields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Probe")
            .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
            .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
            .child(div().id("first").track_focus(&self.first))
            .child(div().id("second").track_focus(&self.second))
    }
}

#[gpui::test]
fn tab_and_shift_tab_move_between_tab_stops(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(focus_bindings("Probe")));
    let (view, cx) = cx.add_window_view(|_, cx| TwoFields {
        first: cx.focus_handle().tab_stop(true),
        second: cx.focus_handle().tab_stop(true),
    });
    let (first, second) = view.read_with(cx, |view, _| (view.first.clone(), view.second.clone()));
    cx.update(|window, cx| window.focus(&first, cx));
    // The tab order is collected while a frame paints.
    cx.run_until_parked();

    cx.simulate_keystrokes("tab");
    assert!(cx.update(|window, _| second.is_focused(window)));
    cx.simulate_keystrokes("shift-tab");
    assert!(cx.update(|window, _| first.is_focused(window)));
}

// =========================================================
// keep_focus
// =========================================================

/// How the element that holds focus gets its handle.
#[derive(Clone, Copy)]
enum Handle {
    /// The view owns it, as a control with its own focus handle does.
    Held,
    /// GPUI keeps it with the element, as `.focusable()` does, and
    /// drops it with the element.
    WithElement,
}

/// A window root with the keys of a real one: Escape under the root's
/// context cancels. A section holds the first tab stop, which the
/// tests remove; a second tab stop stays.
struct Keyed {
    root: FocusHandle,
    section: FocusHandle,
    held: FocusHandle,
    stays: FocusHandle,
    handle: Handle,
    shown: bool,
    section_tracked: bool,
    escaped: Count,
    entered: Count,
    _subscriptions: Vec<Subscription>,
}

impl Keyed {
    fn new(handle: Handle, keep: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cx.focus_handle();
        let mut subscriptions = Vec::new();
        if keep {
            subscriptions.push(keep_focus(&root, window, cx));
        }
        let entered = Count::default();
        let counter = entered.clone();
        subscriptions.push(cx.on_focus_in(&root, window, move |_, _, _| counter.bump()));
        Self {
            root,
            section: cx.focus_handle(),
            held: cx.focus_handle().tab_stop(true),
            stays: cx.focus_handle().tab_stop(true),
            handle,
            shown: true,
            section_tracked: false,
            escaped: Count::default(),
            entered,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for Keyed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let escaped = self.escaped.clone();
        let mut section = div().id("section");
        if self.section_tracked {
            section = section.track_focus(&self.section);
        }
        if self.shown {
            section = match self.handle {
                Handle::Held => section.child(div().id("gone").track_focus(&self.held)),
                Handle::WithElement => section.child(div().id("gone").focusable().tab_stop(true)),
            };
        }
        div()
            .key_context("Probe")
            .track_focus(&self.root)
            .on_action(move |_: &Cancel, _, _| escaped.bump())
            .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
            .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
            .child(section)
            .child(div().id("stays").track_focus(&self.stays))
    }
}

fn keyed(
    handle: Handle,
    keep: bool,
    cx: &mut TestAppContext,
) -> (Entity<Keyed>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(focus_bindings("Probe"));
        cx.bind_keys([KeyBinding::new("escape", Cancel, Some("Probe"))]);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Keyed::new(handle, keep, window, cx));
    // GPUI reports focus changes only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

/// Focuses the first tab stop, the element the tests then remove.
fn focus_the_first_stop(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
}

fn remove_the_focused_element(view: &Entity<Keyed>, cx: &mut VisualTestContext) {
    view.update(cx, |keyed, cx| {
        keyed.shown = false;
        cx.notify();
    });
    cx.run_until_parked();
}

fn root_of(view: &Entity<Keyed>, cx: &mut VisualTestContext) -> FocusHandle {
    view.read_with(cx, |keyed, _| keyed.root.clone())
}

#[gpui::test]
fn without_keep_focus_a_key_of_the_root_context_is_lost_with_the_focused_element(
    cx: &mut TestAppContext,
) {
    for handle in [Handle::Held, Handle::WithElement] {
        let (view, cx) = keyed(handle, false, cx);
        focus_the_first_stop(cx);
        remove_the_focused_element(&view, cx);

        cx.simulate_keystrokes("escape");
        let (escaped, root) = (
            view.read_with(cx, |keyed, _| keyed.escaped.get()),
            root_of(&view, cx),
        );
        assert_eq!(escaped, 0, "Escape reaches no handler of the root context");
        assert!(!cx.update(|window, _| root.is_focused(window)));
    }
}

#[gpui::test]
fn keep_focus_gives_the_root_focus_back_and_its_keys_work(cx: &mut TestAppContext) {
    for handle in [Handle::Held, Handle::WithElement] {
        let (view, cx) = keyed(handle, true, cx);
        focus_the_first_stop(cx);
        remove_the_focused_element(&view, cx);

        let root = root_of(&view, cx);
        assert!(cx.update(|window, _| root.is_focused(window)));
        cx.simulate_keystrokes("escape");
        assert_eq!(view.read_with(cx, |keyed, _| keyed.escaped.get()), 1);
    }
}

#[gpui::test]
fn the_new_focus_is_drawn_without_another_redraw(cx: &mut TestAppContext) {
    let (view, cx) = keyed(Handle::Held, true, cx);
    focus_the_first_stop(cx);
    let before = view.read_with(cx, |keyed, _| keyed.entered.get());

    remove_the_focused_element(&view, cx);

    let after = view.read_with(cx, |keyed, _| keyed.entered.get());
    assert_eq!(
        after,
        before + 1,
        "a frame followed the focus move, so the root's focus-in listeners ran"
    );
}

#[gpui::test]
fn focus_goes_to_the_closest_ancestor_that_is_still_drawn(cx: &mut TestAppContext) {
    let (view, cx) = keyed(Handle::Held, true, cx);
    view.update(cx, |keyed, cx| {
        keyed.section_tracked = true;
        cx.notify();
    });
    cx.run_until_parked();
    focus_the_first_stop(cx);
    remove_the_focused_element(&view, cx);

    let section = view.read_with(cx, |keyed, _| keyed.section.clone());
    assert!(cx.update(|window, _| section.is_focused(window)));
}

#[gpui::test]
fn focus_that_did_not_leave_stays_where_it_is(cx: &mut TestAppContext) {
    let (view, cx) = keyed(Handle::Held, true, cx);
    cx.update(|window, cx| window.focus_next(cx));
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    let stays = view.read_with(cx, |keyed, _| keyed.stays.clone());
    assert!(cx.update(|window, _| stays.is_focused(window)));

    remove_the_focused_element(&view, cx);

    assert!(
        cx.update(|window, _| stays.is_focused(window)),
        "removing another element does not move focus"
    );
}
