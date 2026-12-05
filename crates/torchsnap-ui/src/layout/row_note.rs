// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `RowNote`: a line of small text under a row, such as why a value
//! was refused or what an action reported.

use crate::text::label::ScaleStyled;
use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y_text;

#[derive(IntoElement)]
pub struct RowNote {
    id: ElementId,
    text: SharedString,
    color: Hsla,
}

impl RowNote {
    /// The text's 16 pt line.
    pub const LINE_HEIGHT: f32 = 16.0;
    /// The space between the note and what follows it.
    pub const PADDING_BELOW: f32 = 10.0;

    /// A note in `color` (a theme token). `id` must differ from the id of
    /// every other note in the window, since it keys the text's node.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            color,
        }
    }
}

impl RenderOnce for RowNote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .px(px(16.))
            .pb(px(Self::PADDING_BELOW))
            .text_scale_size(TextSize::Sm, &crate::theme::metrics(cx))
            .line_height(px(Self::LINE_HEIGHT))
            .text_color(self.color)
            .child(a11y_text::text(&self.id, "text", self.text))
    }
}

#[cfg(test)]
#[path = "row_note_tests.rs"]
mod tests;
