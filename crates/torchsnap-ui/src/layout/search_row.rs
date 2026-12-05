// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SearchRow`: a magnifier, the search input and an optional element
//! on the right, such as the key hint that closes the search.

use gpui::{AnyElement, App, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px, svg};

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
        div()
            .flex()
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
                    .text_size(px(18.))
                    .line_height(px(28.))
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
mod tests {
    use gpui::{InteractiveElement, TestAppContext};

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    #[gpui::test]
    fn the_row_is_as_high_as_its_padded_line(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || SearchRow::new("Safari").into_any_element());
        assert_eq!(height, SearchRow::HEIGHT);
        let with_trailing = laid_out_height(cx, || {
            SearchRow::new("Safari")
                .trailing(div().h(px(20.)).w(px(30.)))
                .trailing_margin_right(12.0)
                .into_any_element()
        });
        assert_eq!(with_trailing, SearchRow::HEIGHT);
    }

    #[gpui::test]
    fn the_trailing_margin_moves_the_element_left_of_the_padding(cx: &mut TestAppContext) {
        let mut right_edge = |margin: f32| {
            let (_, cx) = probe(cx, move || {
                div()
                    .w(px(400.))
                    .child(
                        SearchRow::new("Safari")
                            .trailing(
                                div()
                                    .debug_selector(|| "trailing".into())
                                    .w(px(30.))
                                    .h(px(20.)),
                            )
                            .trailing_margin_right(margin),
                    )
                    .into_any_element()
            });
            cx.debug_bounds("trailing").expect("drawn").right()
        };
        let plain = right_edge(0.0);
        let moved = right_edge(12.0);
        assert_eq!(f32::from(plain - moved), 12.0);
    }
}
