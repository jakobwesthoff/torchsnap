// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement as _, Styled,
    TestAppContext, VisualTestContext, div,
};

use super::*;
use crate::actions::{FocusNext, FocusPrev, focus_keys, keep_focus, move_focus};
use crate::controls::testing::{Count, click_selector, press};
use crate::traits::Disableable;

/// A window root like the app's: Tab moves through the window, a
/// button sits behind the modal, and the modal is its last child.
struct Host {
    id: &'static str,
    open: bool,
    behind: Count,
    confirmed: Count,
    dismissed: Count,
    cancelled: Count,
    primary_disabled: bool,
    with_primary: bool,
    /// The modal sits in a positioned box in the window's corner
    /// instead of at the root.
    boxed: bool,
    /// The body is a scrolling box of this height, taller than any window.
    scrolling_body: Option<f32>,
}

impl Host {
    fn new() -> Self {
        Self {
            id: "confirm",
            open: true,
            behind: Count::default(),
            confirmed: Count::default(),
            dismissed: Count::default(),
            cancelled: Count::default(),
            primary_disabled: false,
            with_primary: true,
            boxed: false,
            scrolling_body: None,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let behind = self.behind.clone();
        let mut root = div()
            .key_context("Host")
            .relative()
            .size_full()
            .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
            .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
            .child(
                div()
                    .debug_selector(|| "behind".into())
                    .child(Button::new("behind", "Behind").on_click(move |_, _| behind.bump())),
            );
        if self.open {
            let (confirmed, dismissed, cancelled) = (
                self.confirmed.clone(),
                self.dismissed.clone(),
                self.cancelled.clone(),
            );
            let mut modal = Modal::new(self.id, "Install gadget")
                .child(div().child("Review the permissions."))
                .secondary(Button::new("dismiss", "Not now").on_click(move |_, _| dismissed.bump()))
                .on_cancel(move |_, _| cancelled.bump());
            if let Some(height) = self.scrolling_body {
                modal = modal.child(
                    div()
                        .id("scrolling-body")
                        .debug_selector(|| "scrolling-body".into())
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(div().h(px(height))),
                );
            }
            if self.with_primary {
                modal = modal.primary(
                    Button::new("confirm", "Install")
                        .disabled(self.primary_disabled)
                        .on_click(move |_, _| confirmed.bump()),
                );
            }
            root = if self.boxed {
                root.child(
                    div()
                        .debug_selector(|| "box".into())
                        .absolute()
                        .top(px(10.))
                        .left(px(20.))
                        .w(px(300.))
                        .h(px(200.))
                        .child(modal),
                )
            } else {
                root.child(modal)
            };
        }
        root
    }
}

fn open(cx: &mut TestAppContext, host: Host) -> (Entity<Host>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(focus_keys("Host").bindings(gpui::OperatingSystem::Mac));
        cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
    });
    let (view, cx) = cx.add_window_view(|_, _| host);
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn the_scrim_covers_the_window_and_the_card_is_capped(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Host::new());
    let window = cx.update(|window, _| window.viewport_size());
    let scrim = cx.debug_bounds("modal-scrim").expect("the scrim is drawn");
    assert_eq!(scrim.size, window);
    let card = cx.debug_bounds("modal-card").expect("the card is drawn");
    assert_eq!(f32::from(card.size.width), Modal::MAX_WIDTH);
    assert_eq!(card.center(), scrim.center());
}

#[gpui::test]
fn a_click_on_the_scrim_does_not_reach_what_is_behind(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    click_selector(cx, "behind");
    let (behind, cancelled) =
        view.read_with(cx, |host, _| (host.behind.get(), host.cancelled.get()));
    assert_eq!(behind, 0, "the button behind the scrim stays untouched");
    assert_eq!(cancelled, 0, "a click on the scrim does not cancel");
}

#[gpui::test]
fn without_the_modal_the_button_behind_is_clickable(cx: &mut TestAppContext) {
    let mut host = Host::new();
    host.open = false;
    let (view, cx) = open(cx, host);
    click_selector(cx, "behind");
    assert_eq!(view.read_with(cx, |host, _| host.behind.get()), 1);
}

#[gpui::test]
fn escape_runs_the_cancel_handler_once(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |host, _| host.cancelled.get()), 1);
}

#[gpui::test]
fn escape_still_cancels_after_a_click_on_the_card_or_the_scrim(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    click_selector(cx, "modal-card");
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |host, _| host.cancelled.get()), 1);
    // The scrim's corner is outside the card.
    let scrim = cx.debug_bounds("modal-scrim").expect("the scrim is drawn");
    cx.simulate_click(
        scrim.origin + gpui::point(gpui::px(2.), gpui::px(2.)),
        gpui::Modifiers::default(),
    );
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |host, _| host.cancelled.get()), 2);
}

#[gpui::test]
fn escape_without_a_handler_does_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac)));
    let (_, cx) = cx.add_window_view(|_, _| {
        struct Bare;
        impl Render for Bare {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .relative()
                    .size_full()
                    .child(Modal::new("bare", "Notice").primary(Button::new("ok", "OK")))
            }
        }
        Bare
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("modal-card").is_some());
}

#[gpui::test]
fn the_primary_button_has_focus_on_open_and_enter_confirms(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    press(cx, "enter");
    let (confirmed, dismissed) =
        view.read_with(cx, |host, _| (host.confirmed.get(), host.dismissed.get()));
    assert_eq!(confirmed, 1, "enter runs the primary button");
    assert_eq!(dismissed, 0);
}

#[gpui::test]
fn a_modal_in_a_positioned_box_covers_that_box(cx: &mut TestAppContext) {
    let mut host = Host::new();
    host.boxed = true;
    let (_, cx) = open(cx, host);
    let area = cx.debug_bounds("box").expect("the box is drawn");
    let scrim = cx.debug_bounds("modal-scrim").expect("the scrim is drawn");
    assert_eq!(scrim, area);
}

#[gpui::test]
fn a_disabled_primary_button_hands_focus_to_the_first_control(cx: &mut TestAppContext) {
    let mut host = Host::new();
    host.primary_disabled = true;
    let (view, cx) = open(cx, host);
    press(cx, "enter");
    let (confirmed, dismissed) =
        view.read_with(cx, |host, _| (host.confirmed.get(), host.dismissed.get()));
    assert_eq!(confirmed, 0);
    assert_eq!(dismissed, 1, "the secondary button took the focus");
}

#[gpui::test]
fn a_modal_without_a_primary_button_focuses_its_first_control(cx: &mut TestAppContext) {
    let mut host = Host::new();
    host.with_primary = false;
    let (view, cx) = open(cx, host);
    press(cx, "enter");
    assert_eq!(view.read_with(cx, |host, _| host.dismissed.get()), 1);
}

#[gpui::test]
fn tab_stays_inside_the_modal(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    // Focus starts on the primary button, the last control: Tab wraps
    // to the first one and never reaches the button behind.
    cx.simulate_keystrokes("tab");
    press(cx, "enter");
    let dismissed = view.read_with(cx, |host, _| host.dismissed.get());
    assert_eq!(dismissed, 1, "tab wrapped to the secondary button");
    cx.simulate_keystrokes("shift-tab");
    press(cx, "enter");
    let (confirmed, behind) =
        view.read_with(cx, |host, _| (host.confirmed.get(), host.behind.get()));
    assert_eq!(confirmed, 1, "shift-tab wrapped back to the primary button");
    assert_eq!(behind, 0);
}

#[gpui::test]
fn the_modal_keeps_its_focus_across_a_re_render(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    cx.simulate_keystrokes("tab");
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    press(cx, "enter");
    let (confirmed, dismissed) =
        view.read_with(cx, |host, _| (host.confirmed.get(), host.dismissed.get()));
    assert_eq!(dismissed, 1, "focus stayed where the user moved it");
    assert_eq!(confirmed, 0, "the re-render did not refocus the primary");
}

#[gpui::test]
fn a_modal_under_a_new_id_takes_focus_again(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Host::new());
    cx.simulate_keystrokes("tab");
    view.update(cx, |host, cx| {
        host.id = "another";
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, "enter");
    let confirmed = view.read_with(cx, |host, _| host.confirmed.get());
    assert_eq!(confirmed, 1, "the new modal focused its primary button");
}

// =========================================================
// Focus returns to the opener
// =========================================================

/// A window root that keeps focus, with a button behind a modal and
/// a second control to move on to.
struct Returning {
    root: FocusHandle,
    other: FocusHandle,
    id: &'static str,
    key: Option<&'static str>,
    open: bool,
    behind_shown: bool,
    _keep: gpui::Subscription,
}

impl Returning {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cx.focus_handle();
        let keep = keep_focus(&root, window, cx);
        Self {
            root,
            other: cx.focus_handle().tab_stop(true),
            id: "first",
            key: None,
            open: false,
            behind_shown: true,
            _keep: keep,
        }
    }
}

impl Render for Returning {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .key_context("Host")
            .track_focus(&self.root)
            .relative()
            .size_full()
            .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
            .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx));
        if self.behind_shown {
            root = root.child(Button::new("behind", "Behind"));
        }
        root = root.child(div().id("other").track_focus(&self.other));
        if self.open {
            let mut modal =
                Modal::new(self.id, "Install gadget").primary(Button::new("confirm", "Install"));
            if let Some(key) = self.key {
                modal = modal.focus_return(key);
            }
            root = root.child(modal);
        }
        root
    }
}

/// An activated window over [`Returning`] with focus on the button
/// behind the modal.
fn returning(cx: &mut TestAppContext) -> (Entity<Returning>, FocusHandle, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(focus_keys("Host").bindings(gpui::OperatingSystem::Mac));
        cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
    });
    let (view, cx) = cx.add_window_view(Returning::new);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    let behind = cx
        .update(|window, cx| window.focused(cx))
        .expect("the button behind has focus");
    (view, behind, cx)
}

fn set(view: &Entity<Returning>, cx: &mut VisualTestContext, change: impl FnOnce(&mut Returning)) {
    view.update(cx, |host, cx| {
        change(host);
        cx.notify();
    });
    cx.run_until_parked();
}

fn focused_is(handle: &FocusHandle, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| handle.is_focused(window))
}

#[gpui::test]
fn closing_the_modal_returns_focus_to_the_control_that_had_it(cx: &mut TestAppContext) {
    let (view, behind, cx) = returning(cx);
    set(&view, cx, |host| host.open = true);
    assert!(!focused_is(&behind, cx), "the modal took focus");

    set(&view, cx, |host| host.open = false);

    assert!(focused_is(&behind, cx), "focus is back on the button");
    cx.simulate_keystrokes("tab");
    let other = view.read_with(cx, |host, _| host.other.clone());
    assert!(focused_is(&other, cx), "Tab moves on from the button");
}

#[gpui::test]
fn a_modal_replaced_under_the_same_return_key_remembers_the_first_opener(cx: &mut TestAppContext) {
    let (view, behind, cx) = returning(cx);
    set(&view, cx, |host| {
        host.open = true;
        host.key = Some("review");
    });
    set(&view, cx, |host| host.id = "second");

    set(&view, cx, |host| host.open = false);

    assert!(focused_is(&behind, cx));
}

#[gpui::test]
fn a_modal_replaced_without_a_shared_key_forgets_the_opener(cx: &mut TestAppContext) {
    let (view, behind, cx) = returning(cx);
    set(&view, cx, |host| host.open = true);
    set(&view, cx, |host| host.id = "second");

    set(&view, cx, |host| host.open = false);

    assert!(!focused_is(&behind, cx));
    let root = view.read_with(cx, |host, _| host.root.clone());
    assert!(focused_is(&root, cx), "keep_focus left it on the window");
}

#[gpui::test]
fn focus_that_the_closer_moved_on_purpose_stays(cx: &mut TestAppContext) {
    let (view, _, cx) = returning(cx);
    set(&view, cx, |host| host.open = true);
    let other = view.read_with(cx, |host, _| host.other.clone());

    view.update_in(cx, |host, window, cx| {
        host.open = false;
        host.other.focus(window, cx);
        cx.notify();
    });
    cx.run_until_parked();

    assert!(focused_is(&other, cx));
}

#[gpui::test]
fn an_opener_that_left_the_window_is_not_refocused(cx: &mut TestAppContext) {
    let (view, behind, cx) = returning(cx);
    set(&view, cx, |host| host.open = true);
    set(&view, cx, |host| host.behind_shown = false);

    set(&view, cx, |host| host.open = false);

    assert!(!focused_is(&behind, cx));
    let root = view.read_with(cx, |host, _| host.root.clone());
    assert!(focused_is(&root, cx));
}

#[test]
fn the_dialog_is_modal_and_named_by_its_title() {
    assert_eq!(
        accessible(&"Install gadget".into()),
        Accessible::labelled(Role::Dialog, "Install gadget").modal()
    );
}

#[test]
fn what_is_behind_is_hidden_from_assistive_technology_only_while_open() {
    assert_eq!(
        behind_accessible(true),
        Some(Accessible::new(Role::Group).hidden())
    );
    assert_eq!(behind_accessible(false), None);
}

/// A window with a button behind a modal, as the settings window has.
struct Behind {
    open: bool,
}

impl Render for Behind {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(
                BehindModal::new("behind", self.open)
                    .size_full()
                    .child(div().debug_selector(|| "content".into()).h(px(40.))),
            )
            .children(self.open.then(|| Modal::new("m", "Title")))
    }
}

#[gpui::test]
fn hiding_what_is_behind_leaves_its_layout_alone(cx: &mut TestAppContext) {
    let mut sizes = Vec::new();
    for open in [false, true] {
        let (_, cx) = cx.add_window_view(move |_, _| Behind { open });
        cx.run_until_parked();
        sizes.push(cx.debug_bounds("content").expect("the content"));
    }
    assert_eq!(sizes[0], sizes[1]);
}

#[test]
fn escape_is_bound_to_cancel_in_the_modal_context() {
    let bindings = keys().bindings(gpui::OperatingSystem::Mac);
    assert_eq!(bindings.len(), 1);
    assert!(bindings[0].action().partial_eq(&Cancel));
}

#[gpui::test]
fn what_is_behind_carries_the_hidden_selector_only_while_open(cx: &mut TestAppContext) {
    for open in [false, true] {
        let (_, cx) = cx.add_window_view(move |_, _| Behind { open });
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds(BEHIND_MODAL_HIDDEN_SELECTOR).is_some(),
            open
        );
    }
}

#[gpui::test]
fn a_body_taller_than_the_window_scrolls_inside_a_card_that_fits_the_window(
    cx: &mut TestAppContext,
) {
    let host = Host {
        scrolling_body: Some(5000.),
        ..Host::new()
    };
    let (_, cx) = open(cx, host);
    let window = cx.update(|window, _| window.viewport_size());
    let card = cx.debug_bounds("modal-card").expect("the card is drawn");
    // The scrim leaves 24 points of margin on each side.
    assert_eq!(card.size.height, window.height - px(48.));
    let body = cx
        .debug_bounds("scrolling-body")
        .expect("the body is drawn");
    assert!(
        body.size.height < px(5000.),
        "the body kept its full height"
    );
    assert!(body.bottom() <= card.bottom());
}
