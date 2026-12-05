// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Badge`: a small filled label, such as the source of a record.

use crate::text::label::{StepStyled, TextStep};
use gpui::{
    App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Text, Window, div, px,
};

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
    /// The text colour and the faint tint of the same hue.
    pub(crate) fn colours(self, palette: &Palette) -> (Hsla, Hsla) {
        let text = match self {
            Tone::Neutral => palette.text_secondary,
            Tone::Accent => palette.accent,
            Tone::Error => palette.error,
            Tone::Success => palette.success,
            Tone::Warning => palette.warning,
        };
        (text, text.opacity(0.15))
    }
}

#[derive(IntoElement)]
pub struct Badge {
    id: ElementId,
    text: SharedString,
    tone: Tone,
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
            description: None,
        }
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
        let (text, tint) = self.tone.colours(&theme::palette(cx));
        let accessible = self.accessible();
        let text_node = self.text_node();
        let badge = div()
            .h(px(Self::HEIGHT))
            .px(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(4.))
            .bg(tint)
            .text_color(text)
            .text_step(TextStep::Caption, &crate::theme::metrics(cx))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap();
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
