// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Banner` layout component: a one-message bar for errors, notices
//! and the restart prompt, with an optional action and a dismiss button.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px, svg,
};

use super::{Handler, tab_stop_button};
use crate::a11y::{Accessible, Role};
use crate::controls::Ring;
use crate::theme;

const ERROR_ICON: &str = "heroicons/exclamation-circle.svg";
const INFO_ICON: &str = "heroicons/information-circle.svg";
const DISMISS_ICON: &str = "heroicons/x-mark.svg";

/// What the banner says about the message, which decides its colour and
/// how assistive technology announces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    /// Something failed. Announced at once.
    Error,
    /// Something the user can act on, such as a restart or an update.
    Info,
    /// Something the user may want to know, such as dropped log lines.
    Notice,
}

#[derive(IntoElement)]
pub struct Banner {
    id: ElementId,
    kind: BannerKind,
    message: SharedString,
    action: Option<(SharedString, Handler)>,
    dismiss: Option<(SharedString, Handler)>,
    /// Prefix of the debug selectors of the buttons.
    selector: &'static str,
    /// How much of the icon and the message shows.
    dim: f32,
    /// Part of the message node's id, see [`Banner::announcement`].
    announcement: Option<u64>,
}

impl Banner {
    /// The height of a banner whose message fits one line.
    pub const HEIGHT: f32 = 40.0;
    /// The side of the dismiss button.
    pub const BUTTON_SIZE: f32 = 24.0;

    pub fn new(
        id: impl Into<ElementId>,
        kind: BannerKind,
        message: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            message: message.into(),
            action: None,
            dismiss: None,
            selector: "banner",
            dim: 1.0,
            announcement: None,
        }
    }

    /// Makes the message a new node for each `count`, so assistive
    /// technology announces the same message again. The buttons keep their
    /// nodes and their focus.
    #[must_use]
    pub fn announcement(mut self, count: u64) -> Self {
        self.announcement = Some(count);
        self
    }

    /// Shows the icon and the message at `opacity`, for a banner under a
    /// dimmed row. The buttons stay as they are: a faded button would draw
    /// a faded focus ring, which the ring's contrast does not allow.
    #[must_use]
    pub fn dimmed(mut self, opacity: f32) -> Self {
        self.dim = opacity;
        self
    }

    /// Names the buttons' debug selectors `<selector>-action` and
    /// `<selector>-dismiss` instead of `banner-action` and
    /// `banner-dismiss`, so a window with two banners can tell them apart.
    #[must_use]
    pub fn selector(mut self, selector: &'static str) -> Self {
        self.selector = selector;
        self
    }

    /// A text button after the message, such as "Restart".
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }

    /// An icon button that closes the banner. A button with no text needs
    /// `label` for assistive technology.
    #[must_use]
    pub fn dismiss(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.dismiss = Some((label.into(), Rc::new(handler)));
        self
    }
}

/// An error interrupts a screen reader; the other kinds wait their turn.
/// The message is a string child, which assistive technology does not
/// see, so the node carries it as its label.
fn accessible(kind: BannerKind, message: &SharedString) -> Accessible {
    let role = match kind {
        BannerKind::Error => Role::Alert,
        BannerKind::Info | BannerKind::Notice => Role::Status,
    };
    Accessible::labelled(role, message.clone())
}

/// The ids of the row and of the message node in it. Only the message node
/// changes with `announcement`; the buttons are its siblings under the
/// row, so they keep their element ids, and with them their nodes for
/// assistive technology.
fn ids(id: &ElementId, announcement: Option<u64>) -> (ElementId, ElementId) {
    let name: SharedString = match announcement {
        None => "message".into(),
        Some(count) => format!("message-{count}").into(),
    };
    (
        id.clone(),
        ElementId::NamedChild(Arc::new(id.clone()), name),
    )
}

impl RenderOnce for Banner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (tint, icon) = match self.kind {
            BannerKind::Error => (palette.error, ERROR_ICON),
            BannerKind::Info => (palette.accent, INFO_ICON),
            BannerKind::Notice => (palette.text_secondary, INFO_ICON),
        };

        let selector = self.selector;
        let action = self.action.map(|(label, handler)| {
            let action_ring = Ring::kept((self.id.clone(), "action-focus"), 6., window, cx);
            Accessible::labelled(Role::Button, label.clone())
                .apply(tab_stop_button(
                    ("action", 0_usize),
                    handler,
                    action_ring,
                    cx,
                ))
                .debug_selector(move || format!("{selector}-action"))
                .flex_none()
                .h(px(Self::BUTTON_SIZE))
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tint)
                .hover(|style| style.bg(tint.opacity(0.12)))
                .child(label)
        });
        let dismiss = self.dismiss.map(|(label, handler)| {
            let dismiss_ring = Ring::kept((self.id.clone(), "dismiss-focus"), 6., window, cx);
            Accessible::labelled(Role::Button, label).apply(
                tab_stop_button(("dismiss", 0_usize), handler, dismiss_ring, cx)
                    .debug_selector(move || format!("{selector}-dismiss"))
                    .flex_none()
                    .size(px(Self::BUTTON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|style| style.bg(tint.opacity(0.12)))
                    .child(svg().path(DISMISS_ICON).size(px(14.)).text_color(tint)),
            )
        });

        let (row_id, message_id) = ids(&self.id, self.announcement);
        let message = accessible(self.kind, &self.message).apply(
            div()
                .id(message_id)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .child(
                    svg()
                        .path(icon)
                        .size(px(16.))
                        .flex_none()
                        .text_color(tint)
                        .opacity(self.dim),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .opacity(self.dim)
                        .child(self.message),
                ),
        );
        div()
            .id(row_id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(7.))
            .min_h(px(Self::HEIGHT))
            .rounded(px(8.))
            .border(px(1.))
            .border_color(match self.kind {
                BannerKind::Notice => palette.border,
                _ => tint.opacity(0.3),
            })
            .bg(match self.kind {
                BannerKind::Notice => palette.surface_inset,
                _ => tint.opacity(0.1),
            })
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(palette.text_primary)
            .child(message)
            .children(action)
            .children(dismiss)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Bounds, IntoElement, Modifiers, Pixels, Point, TestAppContext};

    use super::*;
    use crate::controls::testing::press;
    use crate::test_support::{laid_out_height, probe};

    fn centre(bounds: Bounds<Pixels>) -> Point<Pixels> {
        bounds.center()
    }

    #[gpui::test]
    fn a_one_line_banner_has_its_fixed_height(cx: &mut TestAppContext) {
        for kind in [BannerKind::Error, BannerKind::Info, BannerKind::Notice] {
            let plain = laid_out_height(cx, move || {
                Banner::new("b", kind, "Something happened").into_any_element()
            });
            assert_eq!(plain, Banner::HEIGHT, "{kind:?}");
            let full = laid_out_height(cx, move || {
                Banner::new("b", kind, "Something happened")
                    .action("Restart", |_, _| {})
                    .dismiss("Dismiss", |_, _| {})
                    .into_any_element()
            });
            assert_eq!(full, Banner::HEIGHT, "{kind:?} with buttons");
        }
    }

    #[test]
    fn an_error_is_an_alert_and_the_rest_are_status_and_each_carries_its_message() {
        let message: SharedString = "No network".into();
        assert_eq!(
            accessible(BannerKind::Error, &message),
            Accessible::labelled(Role::Alert, "No network")
        );
        assert_eq!(
            accessible(BannerKind::Info, &message),
            Accessible::labelled(Role::Status, "No network")
        );
        assert_eq!(
            accessible(BannerKind::Notice, &message),
            Accessible::labelled(Role::Status, "No network")
        );
    }

    /// A banner with a counting action and dismiss button.
    fn counting(
        action: &Rc<Cell<u32>>,
        dismissed: &Rc<Cell<u32>>,
    ) -> impl Fn() -> gpui::AnyElement + 'static {
        let action = action.clone();
        let dismissed = dismissed.clone();
        move || {
            let action = action.clone();
            let dismissed = dismissed.clone();
            Banner::new("b", BannerKind::Info, "Restart to finish")
                .action("Restart", move |_, _| action.set(action.get() + 1))
                .dismiss("Dismiss", move |_, _| dismissed.set(dismissed.get() + 1))
                .into_any_element()
        }
    }

    #[gpui::test]
    fn a_named_banner_names_its_buttons_after_itself(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            Banner::new("b", BannerKind::Error, "Could not save")
                .selector("save-failure")
                .action("Retry", |_, _| {})
                .dismiss("Dismiss", |_, _| {})
                .into_any_element()
        });
        assert!(cx.debug_bounds("save-failure-action").is_some());
        assert!(cx.debug_bounds("save-failure-dismiss").is_some());
        assert!(cx.debug_bounds("banner-action").is_none());
        assert!(cx.debug_bounds("banner-dismiss").is_none());
    }

    #[gpui::test]
    fn the_buttons_fire_on_click(cx: &mut TestAppContext) {
        let (action, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (_, cx) = probe(cx, counting(&action, &dismissed));

        let action_bounds = cx
            .debug_bounds("banner-action")
            .expect("the action is drawn");
        cx.simulate_click(centre(action_bounds), Modifiers::none());
        assert_eq!((action.get(), dismissed.get()), (1, 0));

        let dismiss_bounds = cx.debug_bounds("banner-dismiss").expect("dismiss is drawn");
        cx.simulate_click(centre(dismiss_bounds), Modifiers::none());
        assert_eq!((action.get(), dismissed.get()), (1, 1));
    }

    #[gpui::test]
    fn the_buttons_are_tab_stops_that_fire_on_enter_and_space(cx: &mut TestAppContext) {
        let (action, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (_, cx) = probe(cx, counting(&action, &dismissed));

        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(
            (action.get(), dismissed.get()),
            (2, 0),
            "first stop is the action"
        );

        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "enter");
        assert_eq!(
            (action.get(), dismissed.get()),
            (2, 1),
            "second stop is dismiss"
        );

        cx.simulate_keystrokes("a");
        assert_eq!(
            (action.get(), dismissed.get()),
            (2, 1),
            "other keys do nothing"
        );
    }

    #[gpui::test]
    fn the_rings_of_the_buttons_stand_off_them_with_grown_corners(cx: &mut TestAppContext) {
        use crate::controls::testing::{focus_first_tab_stop, ring_quad};
        use crate::focus_ring::REACH;

        let (action, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (_, cx) = probe(cx, counting(&action, &dismissed));
        let reach = px(REACH);
        focus_first_tab_stop(cx);
        for (selector, step) in [("banner-action", false), ("banner-dismiss", true)] {
            if step {
                cx.update(|window, cx| window.focus_next(cx));
                cx.run_until_parked();
            }
            let button = cx.debug_bounds(selector).expect(selector);
            let (ring, radius) = ring_quad(cx).expect("a ring round the focused button");
            assert_eq!(
                ring.origin,
                button.origin - gpui::point(reach, reach),
                "{selector}"
            );
            assert_eq!(
                ring.size,
                button.size + gpui::size(reach * 2., reach * 2.),
                "{selector}"
            );
            assert_eq!(radius, 6. + REACH, "{selector}");
        }
    }

    #[gpui::test]
    fn a_banner_without_buttons_draws_none(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            Banner::new("b", BannerKind::Notice, "Dropped 12 lines").into_any_element()
        });
        assert!(cx.debug_bounds("banner-action").is_none());
        assert!(cx.debug_bounds("banner-dismiss").is_none());
    }

    #[test]
    fn each_announcement_is_a_node_of_its_own() {
        let id: ElementId = "b".into();
        let (_, plain) = ids(&id, None);
        let (_, first) = ids(&id, Some(0));
        let (_, again) = ids(&id, Some(1));
        assert_ne!(first, again);
        assert_ne!(plain, first);
        assert_ne!(plain, again);
    }

    /// The buttons are children of the row, so a row that kept its id
    /// keeps their nodes for assistive technology.
    #[test]
    fn a_new_announcement_keeps_the_row_and_so_the_nodes_of_the_buttons() {
        let id: ElementId = "b".into();
        for announcement in [None, Some(0), Some(1)] {
            let (row, message) = ids(&id, announcement);
            assert_eq!(row, id, "{announcement:?}");
            assert_ne!(message, row, "{announcement:?}");
        }
    }

    #[gpui::test]
    fn a_new_announcement_keeps_the_focus_on_the_action(cx: &mut TestAppContext) {
        use crate::controls::testing::focus_first_tab_stop;

        let action = Rc::new(Cell::new(0));
        let count = Rc::new(Cell::new(0_u64));
        let (_, cx) = probe(cx, {
            let action = action.clone();
            let count = count.clone();
            move || {
                let action = action.clone();
                Banner::new("b", BannerKind::Error, "Could not save")
                    .announcement(count.get())
                    .action("Retry", move |_, _| action.set(action.get() + 1))
                    .into_any_element()
            }
        });
        focus_first_tab_stop(cx);

        count.set(1);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        press(cx, "enter");

        assert_eq!(action.get(), 1, "the focus stayed on the action");
    }
}
