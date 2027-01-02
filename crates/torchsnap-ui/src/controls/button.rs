// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Button` control: a label, an icon or both that runs a handler.

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::focus_ring::RingGroup;
use crate::icon::Icon;
use crate::primitive::style;
use crate::theme::{Metrics, Theme};
use crate::traits::{Disableable, Sizable};
use torchsnap_ui_kit::components::{ButtonKind, ButtonSize};
use torchsnap_ui_kit::tokens::{Color, Scale, Step, TextSize};

use super::interaction::{Handler, Ring, interactive};
use crate::text::label::ScaleStyled;

enum Content {
    Label(SharedString),
    Icon(Icon),
    IconLabel(Icon, SharedString),
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    content: Content,
    accessible: Accessible,
    kind: ButtonKind,
    size: ButtonSize,
    focus_handle: Option<FocusHandle>,
    on_click: Option<Handler>,
    ring_group: Option<(RingGroup, usize)>,
    window_control: bool,
}

/// The look of a window button that a title bar draws (ADR 155): a grey
/// icon without a fill at rest, and the accent's step 4 behind an icon in
/// its step 11 under the pointer.
const WINDOW_CONTROL_ICON: Color = Color::Neutral(Step::of(11));
const WINDOW_CONTROL_FILL: Color = Color::Accent(Step::of(4));
const WINDOW_CONTROL_HOVER_ICON: Color = Color::Accent(Step::of(11));

/// The hover group a window button's icon follows, so the icon changes
/// colour when the pointer is anywhere on the button.
const WINDOW_CONTROL_GROUP: &str = "window-control";

impl Button {
    /// The height a button of `size` has: `control_lg` for a regular one,
    /// `control_sm` for a small one.
    pub fn height(size: ButtonSize, metrics: &Metrics) -> Pixels {
        match size {
            ButtonSize::Regular => metrics.control_lg,
            ButtonSize::Small => metrics.control_sm,
        }
    }

    /// A button whose visible `label` names it. GPUI draws a string child
    /// as text assistive technology does not see, so the label is also the
    /// accessible name.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self::build(
            id.into(),
            Content::Label(label.clone()),
            Accessible::labelled(Role::Button, label),
        )
    }

    /// A square button showing `icon`. Nothing visible names it, so
    /// `aria_label` is required. The icon keeps its own colour, which makes
    /// this a quiet or outline button: the accent and error fills would
    /// need a light icon.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, aria_label: impl Into<SharedString>) -> Self {
        Self::build(
            id.into(),
            Content::Icon(icon),
            Accessible::labelled(Role::Button, aria_label),
        )
    }

    /// A button showing `icon` before its `label`. The label is the
    /// accessible name, as with [`Button::new`]; the icon keeps its own
    /// colour, as with [`Button::icon`].
    pub fn with_icon(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self::build(
            id.into(),
            Content::IconLabel(icon, label.clone()),
            Accessible::labelled(Role::Button, label),
        )
    }

    /// Names the button for assistive technology in place of its visible
    /// text, for a label such as "Uninstall" that repeats on a page and
    /// needs the thing it acts on.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessible.label = Some(label.into());
        self
    }

    /// Adds text that assistive technology reads after the name, such as
    /// what a tooltip says.
    #[must_use]
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.accessible.description = Some(description.into());
        self
    }

    fn build(id: ElementId, content: Content, accessible: Accessible) -> Self {
        Self {
            id,
            content,
            accessible,
            // The kit's own default is `Outline`. A host button is quiet
            // unless a call site asks for more.
            kind: ButtonKind::Quiet,
            size: ButtonSize::default(),
            focus_handle: None,
            on_click: None,
            ring_group: None,
            window_control: false,
        }
    }

    #[must_use]
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// Leaves the drawing of the focus ring to `group`, for a button whose
    /// ring reaches a neighbour that has a fill. The button is member
    /// `index` of the group.
    #[must_use]
    pub fn ring_group(mut self, group: &RingGroup, index: usize) -> Self {
        self.ring_group = Some((group.clone(), index));
        self
    }

    /// Focuses the button through `handle`, so its owner can move focus to
    /// it from code (a modal focuses its primary button when it opens).
    #[must_use]
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Makes the button one of the window buttons a drawn title bar shows
    /// (close, minimize, maximize). It takes the window buttons' look and
    /// is no tab stop (ADR 155).
    #[must_use]
    pub fn window_control(mut self) -> Self {
        self.window_control = true;
        self
    }

    /// Runs on a click, and on Enter or Space while focused.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// The text, the fill at rest (none for a quiet kind), the fill under
/// the pointer and the fill while pressed. A filled button sits on step 9
/// of its scale with the scale's contrast colour as text, and takes step
/// 10 under the pointer and while pressed. A danger fill instead darkens
/// to a wash of itself at 90 % and then 80 %. A tinted button sits on step
/// 3 with step 11 as text, and takes steps 4 and 5. The other kinds gain a
/// quiet background.
fn kind_colours(kind: ButtonKind, theme: &Theme) -> (Hsla, Option<Hsla>, Hsla, Hsla) {
    let palette = &theme.colors;
    match kind {
        ButtonKind::Filled(scale) => {
            let fill = style::colour(scale.step(Step::of(9)), theme);
            let (hover, pressed) = match scale {
                Scale::Danger => (style::tint(fill, 0.9), style::tint(fill, 0.8)),
                _ => {
                    let step_10 = style::colour(scale.step(Step::of(10)), theme);
                    (step_10, step_10)
                }
            };
            (
                style::colour(Color::Contrast(scale), theme),
                Some(fill),
                hover,
                pressed,
            )
        }
        ButtonKind::Tinted(scale) => {
            let at = |step| style::colour(scale.step(Step::of(step)), theme);
            (at(11), Some(at(3)), at(4), at(5))
        }
        ButtonKind::Quiet => (palette.text_secondary, None, palette.hover, palette.active),
        ButtonKind::Outline => (palette.text, None, palette.hover, palette.active),
    }
}

/// The colour of the one point border of `kind`, for the kinds that have
/// one.
fn kind_border(kind: ButtonKind, theme: &Theme) -> Option<Hsla> {
    match kind {
        ButtonKind::Outline => Some(theme.colors.border),
        ButtonKind::Tinted(scale) => Some(style::colour(scale.step(Step::of(7)), theme)),
        ButtonKind::Quiet | ButtonKind::Filled(_) => None,
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let height = Button::height(self.size, &theme.metrics);
        let (text_step, padding) = match self.size {
            ButtonSize::Regular => (TextSize::Base, 12.),
            ButtonSize::Small => (TextSize::Sm, 10.),
        };

        let (text, rest, hover, pressed) = if self.window_control {
            let fill = style::colour(WINDOW_CONTROL_FILL, &theme);
            (style::colour(WINDOW_CONTROL_ICON, &theme), None, fill, fill)
        } else {
            kind_colours(self.kind, &theme)
        };

        // Every button has the `md` corner, which its focus ring follows.
        let corner = theme.metrics.radius_md;
        let mut button = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(height)
            .rounded(corner)
            .text_scale(text_step, &theme.metrics)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(text);
        if let Some(fill) = rest {
            button = button.bg(fill);
        }
        let border = kind_border(self.kind, &theme);
        if let Some(border) = border {
            button = button.border_1().border_color(border);
        }
        match self.content {
            Content::Label(label) => button = button.px(px(padding)).child(label),
            Content::Icon(icon) if self.window_control => {
                button = button.w(height).group(WINDOW_CONTROL_GROUP).child(
                    icon.color(WINDOW_CONTROL_ICON)
                        .group_hover_color(WINDOW_CONTROL_GROUP, WINDOW_CONTROL_HOVER_ICON),
                );
            }
            Content::Icon(icon) => button = button.w(height).child(icon),
            Content::IconLabel(icon, label) => {
                button = button.px(px(padding)).gap(px(6.)).child(icon).child(label);
            }
        }
        let disabled = self.accessible.disabled;
        if !disabled {
            button = button
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed));
        }
        // A disabled button takes no focus, so `interactive` leaves its
        // handle unattached and focusing it from code does nothing.
        let tab_stop = !self.window_control;
        let handle = match &self.focus_handle {
            Some(handle) => handle.clone().tab_stop(tab_stop),
            None => window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| {
                    cx.focus_handle().tab_stop(tab_stop)
                })
                .read(cx)
                .clone(),
        };
        let ring = match border {
            // The ring stands off the button's own border.
            Some(_) => Ring::new(handle, f32::from(corner)).bordered(1.),
            None => Ring::new(handle, f32::from(corner)),
        };
        let ring = match &self.ring_group {
            Some((group, index)) => ring.in_group(group, *index),
            None => ring,
        };
        interactive(button, self.accessible, self.on_click, ring, cx)
    }
}

/// A disabled button takes no focus and runs no handler.
impl Disableable for Button {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

impl Sizable for Button {
    fn with_size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

#[cfg(test)]
#[path = "button_tests.rs"]
mod tests;
