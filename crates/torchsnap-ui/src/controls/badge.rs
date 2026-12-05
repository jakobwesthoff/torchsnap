// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Badge`: a small label in the colour of a scale, such as the source of a record or
//! a permission. It is tinted by default, can be outlined instead, or can
//! be a compact marker in a colour of the caller's.

use crate::text::label::ScaleStyled;
use gpui::{
    App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Text, Window, div, px,
};
use torchsnap_ui_kit::tokens::{Color, Scale, Step, TextSize};

use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::primitive::style;
use crate::theme::{Appearance, Theme};

/// The text colour and the faint tint of a badge in `scale`: the scale's
/// text on a tint of its hue.
pub(crate) fn colours(scale: Scale, theme: &Theme) -> (Hsla, Hsla) {
    if let Some(colours) = warning_in_light(scale, theme) {
        return colours;
    }
    let (text, hue) = style::ink(scale);
    (
        style::colour(text, theme),
        style::tint(style::colour(hue, theme), 0.15),
    )
}

/// The text colour and the tint of a compact badge in `scale`. They are
/// those of [`colours`], except that the tint of every scale but a light
/// warning is made of the text colour itself.
fn compact_colours(scale: Scale, theme: &Theme) -> (Hsla, Hsla) {
    if let Some(colours) = warning_in_light(scale, theme) {
        return colours;
    }
    let text = colours(scale, theme).0;
    (text, style::tint(text, 0.15))
}

/// The warning badge of the light theme, which is the only badge that
/// does not follow [`style::ink`]. Amber step 9 is a fill: as text on its
/// own 15 % tint it reaches 1.44:1. Step 11 on a 28 % tint reaches 3.96:1,
/// chosen over darker text to keep the badge amber, and below the 4.5:1
/// floor by decision (colors_tests.rs lists it). The dark theme's
/// step 9 text is readable and stays as `ink` gives it.
fn warning_in_light(scale: Scale, theme: &Theme) -> Option<(Hsla, Hsla)> {
    if scale != Scale::Warning || theme.appearance != Appearance::Light {
        return None;
    }
    Some((
        style::colour(Color::Warning(Step::of(11)), theme),
        style::tint(style::colour(Color::Warning(Step::of(9)), theme), 0.28),
    ))
}

/// The colour of the outline of an outlined badge: the border colour for a
/// neutral badge, the scale's hue at 40 % for any other.
fn outline(scale: Scale, theme: &Theme) -> Hsla {
    match scale {
        Scale::Neutral => style::colour(Color::Border, theme),
        _ => style::tint(style::colour(style::ink(scale).1, theme), 0.4),
    }
}

/// How a badge is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Look {
    /// The text on a faint tint of its scale, 20 pt high.
    Tinted,
    /// The text in its scale with an outline, 20 pt high.
    Outlined,
    /// 10 pt text in the colours of a scale, no fixed height and no
    /// outline. It is smaller, shrinks and wraps with its row, and is
    /// meant for a marker next to a line of text.
    Compact,
}

#[derive(IntoElement)]
pub struct Badge {
    id: ElementId,
    text: SharedString,
    scale: Scale,
    look: Look,
    /// The explanation a sighted person gets as a tooltip.
    description: Option<SharedString>,
}

impl Badge {
    /// `id` must differ from the id of every other badge in the window.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            scale: Scale::Neutral,
            look: Look::Tinted,
            description: None,
        }
    }

    /// A compact badge in `scale`, see [`Look::Compact`].
    pub fn filled(id: impl Into<ElementId>, text: impl Into<SharedString>, scale: Scale) -> Self {
        Self {
            look: Look::Compact,
            scale,
            ..Self::new(id, text)
        }
    }

    /// Draws the badge with an outline in place of the tint.
    #[must_use]
    pub fn outlined(mut self) -> Self {
        self.look = Look::Outlined;
        self
    }

    #[must_use]
    pub fn scale(mut self, scale: Scale) -> Self {
        self.scale = scale;
        self
    }

    /// Adds `description` as the explanation a reader says after the
    /// badge's text, the text a sighted person gets as a tooltip.
    #[must_use]
    pub fn described(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The text of an undescribed badge as a node of its own.
    fn text_node(&self) -> Text {
        a11y_text::text(&self.id, "text", self.text.clone())
    }

    /// What a described badge tells assistive technology. An undescribed
    /// badge is a text node instead, see `render`.
    fn accessible(&self) -> Option<Accessible> {
        let description = self.description.as_ref()?;
        Some(Accessible::labelled(Role::Label, self.text.clone()).described(description.clone()))
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let metrics = theme.metrics;
        let (text, tint) = match self.look {
            Look::Compact => compact_colours(self.scale, &theme),
            Look::Tinted | Look::Outlined => colours(self.scale, &theme),
        };
        let accessible = self.accessible();
        let text_node = self.text_node();
        let badge = match self.look {
            Look::Tinted => div()
                .h(metrics.badge_height)
                .px(px(6.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(metrics.radius_sm)
                .bg(tint)
                .text_color(text)
                .text_scale(TextSize::Xs, &metrics)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
            Look::Outlined => {
                let outline = outline(self.scale, &theme);
                div()
                    .h(metrics.badge_height)
                    .px(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded(metrics.radius_sm)
                    .border_1()
                    .border_color(outline)
                    .text_color(text)
                    .text_scale(TextSize::Xs, &metrics)
                    .whitespace_nowrap()
            }
            Look::Compact => div()
                .px(px(4.))
                .rounded(metrics.radius_sm)
                .bg(tint)
                .text_scale(TextSize::TwoXs, &metrics)
                .font_weight(FontWeight::MEDIUM)
                .text_color(text),
        };
        // A described badge is one node named by its text, so the text
        // inside stays a plain string. Without a description the text is a
        // node of its own.
        match accessible {
            Some(accessible) => accessible
                .apply(badge.id(self.id).child(self.text))
                .into_any_element(),
            None => badge.child(text_node).into_any_element(),
        }
    }
}

#[cfg(test)]
#[path = "badge_tests.rs"]
mod tests;
