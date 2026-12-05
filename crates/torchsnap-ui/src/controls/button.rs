// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Button` control: a label or an icon that runs a handler.

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::focus_ring::RingGroup;
use crate::icon::Icon;
use crate::primitive::style;
use crate::theme;
use crate::traits::{Disableable, Sizable};
use torchsnap_ui_kit::components::ButtonSize;

use super::interaction::{Handler, Ring, interactive};

/// The corner radius of every button, which the focus ring follows.
const CORNER_RADIUS: f32 = 6.;

/// How loudly a button asks to be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// The one main action of a view, on the accent colour.
    Primary,
    /// Text only until hovered.
    #[default]
    Quiet,
    /// An action that deletes or discards something.
    Destructive,
    /// A hairline border and no fill.
    Outline,
}

enum Content {
    Label(SharedString),
    Icon(Icon),
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    content: Content,
    accessible: Accessible,
    variant: ButtonVariant,
    size: ButtonSize,
    focus_handle: Option<FocusHandle>,
    on_click: Option<Handler>,
    ring_group: Option<(RingGroup, usize)>,
}

impl Button {
    /// Height of a regular button.
    pub const HEIGHT: f32 = 32.0;
    /// Height of a small button.
    pub const SMALL_HEIGHT: f32 = 24.0;

    /// The height a button of `size` has.
    pub fn height(size: ButtonSize) -> f32 {
        match size {
            ButtonSize::Regular => Self::HEIGHT,
            ButtonSize::Small => Self::SMALL_HEIGHT,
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
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            focus_handle: None,
            on_click: None,
            ring_group: None,
        }
    }

    #[must_use]
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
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

/// The text, the fill at rest (none for a quiet variant), the fill under
/// the pointer and the fill while pressed. An accent fill darkens to its
/// hover colour and an error fill to a wash of itself at 90 % and then
/// 80 %; the other variants gain a quiet background.
fn variant_colours(
    variant: ButtonVariant,
    palette: &theme::Colors,
) -> (Hsla, Option<Hsla>, Hsla, Hsla) {
    match variant {
        ButtonVariant::Primary => (
            palette.on_accent,
            Some(palette.accent),
            palette.accent_hover,
            palette.accent_hover,
        ),
        ButtonVariant::Destructive => (
            palette.on_accent,
            Some(palette.danger),
            style::tint(palette.danger, 0.9),
            style::tint(palette.danger, 0.8),
        ),
        ButtonVariant::Quiet => (palette.text_secondary, None, palette.hover, palette.active),
        ButtonVariant::Outline => (palette.text, None, palette.hover, palette.active),
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let height = Button::height(self.size);
        let (text_size, line_height, padding) = match self.size {
            ButtonSize::Regular => (14., 20., 12.),
            ButtonSize::Small => (12., 16., 10.),
        };

        let (text, rest, hover, pressed) = variant_colours(self.variant, &palette);

        let mut button = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .rounded(px(CORNER_RADIUS))
            .text_size(px(text_size))
            .line_height(px(line_height))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(text);
        if let Some(fill) = rest {
            button = button.bg(fill);
        }
        if self.variant == ButtonVariant::Outline {
            button = button.border_1().border_color(palette.border);
        }
        match self.content {
            Content::Label(label) => button = button.px(px(padding)).child(label),
            Content::Icon(icon) => button = button.w(px(height)).child(icon),
        }
        let disabled = self.accessible.disabled;
        if !disabled {
            button = button
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed));
        }
        // A disabled button takes no focus, so `interactive` leaves its
        // handle unattached and focusing it from code does nothing.
        let handle = match &self.focus_handle {
            Some(handle) => handle.clone().tab_stop(true),
            None => window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| {
                    cx.focus_handle().tab_stop(true)
                })
                .read(cx)
                .clone(),
        };
        let ring = match self.variant {
            // The outline is the button's own border.
            ButtonVariant::Outline => Ring::new(handle, CORNER_RADIUS).bordered(1.),
            _ => Ring::new(handle, CORNER_RADIUS),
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
