// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `RowNote`: a line of small text under a row, such as why a value
//! was refused or what an action reported.

use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, px,
};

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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .px(px(16.))
            .pb(px(Self::PADDING_BELOW))
            .text_size(px(12.))
            .line_height(px(Self::LINE_HEIGHT))
            .text_color(self.color)
            .child(a11y_text::text(&self.id, "text", self.text))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::test_support::laid_out_height;

    #[gpui::test]
    fn a_one_line_note_is_its_line_and_its_padding_high(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            RowNote::new("note", "Could not save", gpui::black()).into_any_element()
        });
        assert_eq!(height, RowNote::LINE_HEIGHT + RowNote::PADDING_BELOW);
    }

    #[gpui::test]
    fn a_longer_note_wraps_onto_more_lines(cx: &mut TestAppContext) {
        let long = "The shortcut is taken by another app, so Torchsnap cannot register it \
                    for itself until that app lets go of it again.";
        let height = laid_out_height(cx, move || {
            RowNote::new("note", long, gpui::black()).into_any_element()
        });
        assert!(height > RowNote::LINE_HEIGHT + RowNote::PADDING_BELOW);
    }
}
