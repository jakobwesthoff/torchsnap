// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Tag`: a small outlined label, such as a permission, or a smaller
//! filled one in a colour of the caller's.

use gpui::{
    App, ElementId, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Text, Window, div, px,
};

use super::badge::Tone;
use crate::{a11y_text, theme};

#[derive(IntoElement)]
pub struct Tag {
    id: ElementId,
    text: SharedString,
    tone: Tone,
    /// The colour of a filled tag, which replaces the outline.
    filled: Option<Hsla>,
}

impl Tag {
    pub const HEIGHT: f32 = 20.0;

    /// `id` must differ from the id of every other tag in the window.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            tone: Tone::default(),
            filled: None,
        }
    }

    /// A filled tag in `color`: the text in `color` on a 15 % tint of it,
    /// 10 px text, no outline and no fixed height. It is smaller than the
    /// outlined tag, shrinks and wraps with its row, and is meant for a
    /// marker next to a line of text.
    pub fn filled(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            filled: Some(color),
            ..Self::new(id, text)
        }
    }

    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

impl Tag {
    /// The text as a node of its own.
    fn text_node(&self) -> Text {
        a11y_text::text(&self.id, "text", self.text.clone())
    }
}

impl RenderOnce for Tag {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (text, _) = self.tone.colours(&palette);
        let text_node = self.text_node();
        if let Some(color) = self.filled {
            return div()
                .px(px(4.))
                .rounded(px(4.))
                .bg(color.opacity(0.15))
                .text_size(px(10.))
                .line_height(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(text_node)
                .into_any_element();
        }
        let outline = match self.tone {
            Tone::Neutral => palette.border,
            Tone::Accent | Tone::Error | Tone::Success | Tone::Warning => text.opacity(0.4),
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
            .text_size(px(11.))
            .line_height(px(16.))
            .whitespace_nowrap()
            .child(text_node)
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "tag_tests.rs"]
mod tests;
