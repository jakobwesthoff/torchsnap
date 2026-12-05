// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Modal`: a card over a dimmed scrim that blocks the window behind it.
//!
//! Render a modal as a direct child of the window's root element: the
//! scrim is positioned at the root's edges and painted on top of
//! everything else. Escape runs the cancel handler, Tab stays inside the
//! card (see [`FocusTrap`]), and the primary button has focus when the
//! modal opens, so Enter confirms. Clicking the scrim does nothing: the
//! install review and other confirmations end through a button.
//!
//! The card is a modal dialog for assistive technology. Wrap the content
//! behind it in a [`BehindModal`] so that a screen reader cannot walk into
//! it while the modal is open.
//!
//! The focus trap and the open flag live in keyed window state. They
//! survive re-renders for as long as the same `id` is drawn, and a new
//! `id` is a new modal that takes focus again.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyBinding, ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, deferred, div, px,
};

use super::focus_trap::FocusTrap;
use crate::a11y::{Accessible, Role};
use crate::actions::Cancel;
use crate::controls::button::Button;
use crate::layout::Handler;
use crate::theme::{self, Metrics, Theme};

/// The key context of the card. Bindings that only apply while a modal
/// has focus name it.
pub const MODAL_CONTEXT: &str = "Modal";

/// The keys a modal binds: Escape cancels. A window registers them once
/// with `cx.bind_keys`.
pub fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("escape", Cancel, Some(MODAL_CONTEXT))]
}

/// What a modal keeps between frames.
struct ModalState {
    trap: FocusTrap,
    primary: FocusHandle,
    /// Whether a frame has drawn the modal yet, which is when it takes
    /// focus.
    opened: bool,
}

#[derive(IntoElement)]
pub struct Modal {
    id: ElementId,
    title: SharedString,
    body: Vec<AnyElement>,
    secondary: Vec<Button>,
    primary: Option<Button>,
    on_cancel: Option<Handler>,
}

impl Modal {
    /// The widest the card grows (28 rem).
    pub const MAX_WIDTH: f32 = 448.0;

    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: Vec::new(),
            secondary: Vec::new(),
            primary: None,
            on_cancel: None,
        }
    }

    /// The main button of the modal. It has focus on open and sits last
    /// in the row, so Tab ends on it.
    pub fn primary(mut self, button: Button) -> Self {
        self.primary = Some(button);
        self
    }

    /// A further button, shown left of the primary one.
    pub fn secondary(mut self, button: Button) -> Self {
        self.secondary.push(button);
        self
    }

    /// Runs when the user presses Escape.
    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Modal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

/// The dialog is named by its title and marked modal.
fn accessible(title: &SharedString) -> Accessible {
    Accessible::labelled(Role::Dialog, title.clone()).modal()
}

/// What assistive technology is told about the window behind a modal
/// while the modal is open: nothing, the whole area is hidden. Keyboard
/// focus is trapped by [`FocusTrap`], but a screen reader's cursor is not
/// bound by it.
fn behind_accessible(modal_open: bool) -> Option<Accessible> {
    modal_open.then(|| Accessible::new(Role::Group).hidden())
}

/// Wraps the content a modal covers. While `open`, assistive technology
/// cannot reach it, as a native dialog's parent window is out of reach.
/// GPUI at the pinned revision has no `aria_modal`, so this is how the
/// window behind is taken out of the tree. The wrapper has no look of its
/// own: style it like the content it holds.
#[derive(IntoElement)]
pub struct BehindModal {
    id: ElementId,
    open: bool,
    style: StyleRefinement,
    content: Vec<AnyElement>,
}

impl BehindModal {
    pub fn new(id: impl Into<ElementId>, modal_open: bool) -> Self {
        Self {
            id: id.into(),
            open: modal_open,
            style: StyleRefinement::default(),
            content: Vec::new(),
        }
    }
}

impl Styled for BehindModal {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for BehindModal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for BehindModal {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The id is there in both states, so the nodes inside keep their
        // identity when the modal opens and closes.
        let mut wrapper = div().id(self.id);
        wrapper.style().refine(&self.style);
        let wrapper = match behind_accessible(self.open) {
            Some(accessible) => accessible.apply(wrapper),
            None => wrapper,
        };
        wrapper.children(self.content)
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let metrics = Theme::of(cx).metrics;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| ModalState {
            trap: FocusTrap::new(cx),
            primary: cx.focus_handle(),
            opened: false,
        });
        let (trap, primary_handle) = {
            let state = state.read(cx);
            (state.trap.clone(), state.primary.clone())
        };

        // The first frame moves focus in: onto the primary button, or onto
        // the first control if there is none or it is disabled. The
        // deferred call runs once this frame is drawn, so the handles
        // are in the window's tab order and focus tree by then.
        let first_frame = state.update(cx, |state, _| !std::mem::replace(&mut state.opened, true));
        if first_frame {
            let (trap, primary_handle) = (trap.clone(), primary_handle.clone());
            window.defer(cx, move |window, cx| {
                primary_handle.focus(window, cx);
                if !trap.handle().contains_focused(window, cx) {
                    trap.focus_first(window, cx);
                }
            });
        }

        let title = div()
            .id((self.id.clone(), "title"))
            .text_size(metrics.text_base.size)
            .line_height(metrics.text_base.line_height)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_primary)
            .child(self.title.clone());

        let primary = self
            .primary
            .map(|button| button.track_focus(&primary_handle));
        let footer = div()
            .flex()
            .justify_end()
            .gap(Metrics::space(2.))
            .pt(Metrics::space(1.))
            .children(self.secondary)
            .children(primary);

        let on_cancel = self.on_cancel;
        let card = accessible(&self.title).apply(
            div()
                .id((self.id.clone(), "card"))
                .debug_selector(|| "modal-card".into())
                .key_context(MODAL_CONTEXT)
                .flex()
                .flex_col()
                .gap(Metrics::space(3.))
                .w_full()
                .max_w(px(Self::MAX_WIDTH))
                .min_h_0()
                .p(Metrics::space(4.))
                .rounded(metrics.radius_xl)
                .bg(palette.surface_group)
                .shadow_xl()
                .on_action(move |_: &Cancel, window, cx| {
                    if let Some(on_cancel) = &on_cancel {
                        on_cancel(window, cx);
                    }
                })
                .child(title)
                .children(self.body)
                .child(footer),
        );

        let scrim = div()
            .id((self.id, "scrim"))
            .debug_selector(|| "modal-scrim".into())
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p(Metrics::space(6.))
            .bg(palette.modal_scrim)
            .child(trap.attach(card));
        deferred(scrim)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext,
        VisualTestContext, div,
    };

    use super::*;
    use crate::actions::{FocusNext, FocusPrev, focus_bindings, move_focus};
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
            }
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let behind = self.behind.clone();
            let mut root =
                div()
                    .key_context("Host")
                    .relative()
                    .size_full()
                    .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
                    .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
                    .child(div().debug_selector(|| "behind".into()).child(
                        Button::new("behind", "Behind").on_click(move |_, _| behind.bump()),
                    ));
            if self.open {
                let (confirmed, dismissed, cancelled) = (
                    self.confirmed.clone(),
                    self.dismissed.clone(),
                    self.cancelled.clone(),
                );
                let mut modal = Modal::new(self.id, "Install gadget")
                    .child(div().child("Review the permissions."))
                    .secondary(
                        Button::new("dismiss", "Not now").on_click(move |_, _| dismissed.bump()),
                    )
                    .on_cancel(move |_, _| cancelled.bump());
                if self.with_primary {
                    modal = modal.primary(
                        Button::new("confirm", "Install")
                            .disabled(self.primary_disabled)
                            .on_click(move |_, _| confirmed.bump()),
                    );
                }
                root = root.child(modal);
            }
            root
        }
    }

    fn open(cx: &mut TestAppContext, host: Host) -> (Entity<Host>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(focus_bindings("Host"));
            cx.bind_keys(bindings());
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
        cx.update(|cx| cx.bind_keys(bindings()));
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
        let bindings = bindings();
        assert_eq!(bindings.len(), 1);
        assert!(bindings[0].action().partial_eq(&Cancel));
    }
}
