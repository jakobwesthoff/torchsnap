// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Banner` layout component: a one-message bar for errors, notices
//! and the restart prompt, with an optional action and a dismiss button.

use crate::text::label::ScaleStyled;
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui_kit::tokens::{Scale, TextSize};

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px, svg,
};

use super::Handler;
use crate::a11y::{Accessible, Role};
use crate::controls::Ring;
use crate::controls::interaction::{interactive, stop_activation_keys};
use crate::primitive::style;
use crate::theme::{self, Theme};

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

    /// An outlined button after the message, such as "Restart".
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

/// The scale a kind of banner is drawn in: the one place that says which
/// colours an error, an info and a notice take.
fn scale(kind: BannerKind) -> Scale {
    match kind {
        BannerKind::Error => Scale::Danger,
        BannerKind::Info => Scale::Accent,
        BannerKind::Notice => Scale::Neutral,
    }
}

/// The colour of a banner's icon and button labels, and the colour its
/// fill, edge and button hovers are tints of. An error's and an info's
/// text take the text colour of their hue, their tints the solid colour.
fn colours(kind: BannerKind, theme: &Theme) -> (gpui::Hsla, gpui::Hsla) {
    let (text, hue) = style::ink(scale(kind));
    (style::colour(text, theme), style::colour(hue, theme))
}

/// The edge of a banner: a notice has the plain border, the others 30 % of
/// their hue.
fn edge(kind: BannerKind, tint: gpui::Hsla, palette: &theme::Colors) -> gpui::Hsla {
    match kind {
        BannerKind::Notice => palette.border,
        _ => style::tint(tint, 0.3),
    }
}

/// The fill of a banner: a notice has the subtle surface, the others 10 %
/// of their hue.
fn fill(kind: BannerKind, tint: gpui::Hsla, palette: &theme::Colors) -> gpui::Hsla {
    match kind {
        BannerKind::Notice => palette.surface_subtle,
        _ => style::tint(tint, 0.1),
    }
}

/// The fill of a banner's button under the pointer: 12 % of the banner's
/// hue.
fn hover_fill(tint: gpui::Hsla) -> gpui::Hsla {
    style::tint(tint, 0.12)
}

impl RenderOnce for Banner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let palette = theme.colors;
        let metrics = theme.metrics;
        let (ink, tint) = colours(self.kind, &theme);
        let icon = match self.kind {
            BannerKind::Error => ERROR_ICON,
            BannerKind::Info | BannerKind::Notice => INFO_ICON,
        };

        let selector = self.selector;
        let action = self.action.map(|(label, handler)| {
            let action_ring = Ring::kept(
                (self.id.clone(), "action-focus"),
                f32::from(metrics.radius_md),
                window,
                cx,
            )
            .bordered(1.);
            stop_activation_keys(interactive(
                div().id(("action", 0_usize)),
                Accessible::labelled(Role::Button, label.clone()),
                Some(handler),
                action_ring,
                cx,
            ))
            .debug_selector(move || format!("{selector}-action"))
            .flex_none()
            .h(metrics.control_sm)
            .px(px(8.))
            .border_1()
            .border_color(edge(self.kind, tint, &palette))
            .flex()
            .items_center()
            .rounded(metrics.radius_md)
            .text_scale(TextSize::Sm, &crate::theme::metrics(cx))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink)
            .hover(|style| style.bg(hover_fill(tint)))
            .child(label)
        });
        let dismiss = self.dismiss.map(|(label, handler)| {
            let dismiss_ring = Ring::kept(
                (self.id.clone(), "dismiss-focus"),
                f32::from(metrics.radius_md),
                window,
                cx,
            );
            stop_activation_keys(interactive(
                div().id(("dismiss", 0_usize)),
                Accessible::labelled(Role::Button, label),
                Some(handler),
                dismiss_ring,
                cx,
            ))
            .debug_selector(move || format!("{selector}-dismiss"))
            .flex_none()
            .size(metrics.control_sm)
            .flex()
            .items_center()
            .justify_center()
            .rounded(metrics.radius_md)
            .hover(|style| style.bg(hover_fill(tint)))
            .child(svg().path(DISMISS_ICON).size(px(14.)).text_color(ink))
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
                        .text_color(ink)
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
            .rounded(metrics.radius_lg)
            .border(px(1.))
            .border_color(edge(self.kind, tint, &palette))
            .bg(fill(self.kind, tint, &palette))
            .text_scale(TextSize::Base, &crate::theme::metrics(cx))
            .text_color(palette.text)
            .child(message)
            .children(action)
            .children(dismiss)
    }
}

#[cfg(test)]
#[path = "banner_tests.rs"]
mod tests;
