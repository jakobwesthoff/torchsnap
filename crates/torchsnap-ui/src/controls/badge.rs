// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Badge`: a small label in a tone, such as the source of a record or
//! a permission. It is tinted by default, can be outlined instead, or can
//! be a compact marker in a colour of the caller's.

use crate::text::label::ScaleStyled;
use gpui::{
    App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Text, Window, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::theme::{self, Palette};

/// The colour a badge or tag is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Error,
    Success,
    Warning,
}

impl Tone {
    /// The text colour and the faint tint of the tone's hue.
    pub(crate) fn colours(self, palette: &Palette) -> (Hsla, Hsla) {
        let text = match self {
            Tone::Neutral => palette.text_secondary,
            Tone::Accent => palette.accent_text,
            Tone::Error => palette.error_text,
            Tone::Success => palette.success,
            Tone::Warning => palette.warning,
        };
        (text, self.hue(palette).opacity(0.15))
    }

    /// The colour the tint and the outline are made of. It is the text
    /// colour, except for an error and an accent, whose text takes the text
    /// colour of the hue and whose fills the solid colour.
    pub(crate) fn hue(self, palette: &Palette) -> Hsla {
        match self {
            Tone::Neutral => palette.text_secondary,
            Tone::Accent => palette.accent,
            Tone::Error => palette.error,
            Tone::Success => palette.success,
            Tone::Warning => palette.warning,
        }
    }
}

/// How a badge is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Look {
    /// The text on a faint tint of its tone, 20 pt high.
    Tinted,
    /// The text in its tone with an outline, 20 pt high.
    Outlined,
    /// 10 pt text in a colour on a faint tint of it, no fixed height and
    /// no outline. It is smaller, shrinks and wraps with its row, and is
    /// meant for a marker next to a line of text.
    Compact(Hsla),
}

#[derive(IntoElement)]
pub struct Badge {
    id: ElementId,
    text: SharedString,
    tone: Tone,
    look: Look,
    /// The explanation a sighted person gets as a tooltip.
    description: Option<SharedString>,
}

impl Badge {
    pub const HEIGHT: f32 = 20.0;

    /// `id` must differ from the id of every other badge in the window.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            tone: Tone::default(),
            look: Look::Tinted,
            description: None,
        }
    }

    /// A compact badge in `color`, see [`Look::Compact`].
    pub fn filled(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            look: Look::Compact(color),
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
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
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
        let palette = theme::palette(cx);
        let metrics = theme::metrics(cx);
        let (text, tint) = self.tone.colours(&palette);
        let hue = self.tone.hue(&palette);
        let accessible = self.accessible();
        let text_node = self.text_node();
        let badge = match self.look {
            Look::Tinted => div()
                .h(px(Self::HEIGHT))
                .px(px(6.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(4.))
                .bg(tint)
                .text_color(text)
                .text_scale(TextSize::Xs, &metrics)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
            Look::Outlined => {
                let outline = match self.tone {
                    Tone::Neutral => palette.border,
                    Tone::Accent | Tone::Error | Tone::Success | Tone::Warning => hue.opacity(0.4),
                };
                div()
                    .h(px(Self::HEIGHT))
                    .px(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(outline)
                    .text_color(text)
                    .text_scale(TextSize::Xs, &metrics)
                    .whitespace_nowrap()
            }
            Look::Compact(color) => div()
                .px(px(4.))
                .rounded(px(4.))
                .bg(color.opacity(0.15))
                .text_scale(TextSize::TwoXs, &metrics)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color),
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
