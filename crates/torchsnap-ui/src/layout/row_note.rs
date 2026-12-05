// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `RowNote`: small text under a row, such as why a value was
//! refused or what an action reported. The section draws a divider
//! between the row and the note, so the note is a small row of its own
//! and takes a row's vertical padding.

use crate::text::label::ScaleStyled;
use gpui::{
    App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y_text;
use crate::layout::row::Row;

#[derive(IntoElement)]
pub struct RowNote {
    id: ElementId,
    text: SharedString,
    color: Hsla,
}

impl RowNote {
    /// The text's 16 pt line.
    pub const LINE_HEIGHT: f32 = 16.0;
    /// The selector of the text's box, for tests that measure the padding.
    pub const TEXT_SELECTOR: &'static str = "row-note-text";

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
            .py(px(Row::PADDING_Y))
            .text_scale_size(TextSize::Sm, &crate::theme::metrics(cx))
            .line_height(px(Self::LINE_HEIGHT))
            .text_color(self.color)
            .child(
                div()
                    .debug_selector(|| Self::TEXT_SELECTOR.into())
                    .child(a11y_text::text(&self.id, "text", self.text)),
            )
    }
}

#[cfg(test)]
#[path = "row_note_tests.rs"]
mod tests;
