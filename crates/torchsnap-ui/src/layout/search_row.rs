// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SearchRow`: a magnifier, the search input and an optional element
//! on the right, such as the key hint that closes the search.

use crate::flex::h_flex;
use crate::text::label::ScaleStyled;
use gpui::{AnyElement, App, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px, svg};
use torchsnap_ui_kit::tokens::TextSize;

use crate::theme;

#[derive(IntoElement)]
pub struct SearchRow {
    input: AnyElement,
    trailing: Option<AnyElement>,
    trailing_margin_right: f32,
}

impl SearchRow {
    /// A 28 pt line of input with 16 pt above and below.
    pub const HEIGHT: f32 = 16.0 + 28.0 + 16.0;
    /// The row's padding at its right edge, which a trailing element
    /// stands inside of.
    pub const PADDING_RIGHT: f32 = 20.0;

    /// `input` is the text field; the row gives it 18/28 text.
    pub fn new(input: impl IntoElement) -> Self {
        Self {
            input: input.into_any_element(),
            trailing: None,
            trailing_margin_right: 0.0,
        }
    }

    /// An element after the input, which keeps its own size.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// Moves the trailing element left by `margin` points from its place
    /// at the row's padding, for a caller that stands something on it.
    #[must_use]
    pub fn trailing_margin_right(mut self, margin: f32) -> Self {
        self.trailing_margin_right = margin;
        self
    }
}

impl RenderOnce for SearchRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        // The row sets its own alignment so that a parent which centres its
        // text, like the welcome page's column, does not move the input.
        h_flex()
            .text_left()
            .items_center()
            .gap(px(12.))
            .px(px(Self::PADDING_RIGHT))
            .py(px(16.))
            .child(
                svg()
                    .path("heroicons/magnifying-glass.svg")
                    .size(px(20.))
                    .flex_none()
                    .text_color(palette.accent),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Xl, &crate::theme::metrics(cx))
                    .text_color(palette.text_primary)
                    .child(self.input),
            )
            .children(self.trailing.map(|trailing| {
                div()
                    .flex_none()
                    .mr(px(self.trailing_margin_right))
                    .child(trailing)
            }))
    }
}

#[cfg(test)]
#[path = "search_row_tests.rs"]
mod tests;
