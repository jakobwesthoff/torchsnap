// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `StatRow` layout component: a label on the left, a value in
//! tabular figures on the right. The row pads itself, so it stands outside
//! a `Section`, whose frame would add a second inset.

use crate::text::label::ScaleStyled;
use std::sync::Arc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    App, ElementId, FontFeatures, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Text, Window, div, px,
};

use crate::{a11y_text, theme};

#[derive(IntoElement)]
pub struct StatRow {
    id: ElementId,
    label: SharedString,
    value: SharedString,
}

impl StatRow {
    /// The height of a row whose label and value fit on one line. A label
    /// that wraps makes the row grow.
    pub const HEIGHT: f32 = 36.0;
    /// The space above and below the text. With the 20 pt line it gives
    /// `HEIGHT`.
    const PADDING_Y: f32 = 8.0;
    /// The space between the row's edge and its text.
    pub const PADDING_X: f32 = 16.0;

    /// `value` arrives formatted; the row never parses numbers.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.into(),
        }
    }
}

impl StatRow {
    /// The label and the value as text nodes keyed by the row's id, so
    /// that assistive technology reads both and rows never share an id.
    fn texts(&self) -> (Text, Text) {
        (
            a11y_text::text(&self.id, "label", self.label.clone()),
            a11y_text::text(&self.id, "value", self.value.clone()),
        )
    }
}

/// Figures of equal width keep a column of values aligned as they change.
fn tabular_figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

impl RenderOnce for StatRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (label, value) = self.texts();
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(Self::PADDING_X))
            .py(px(Self::PADDING_Y))
            .min_h(px(Self::HEIGHT))
            .text_scale(TextSize::Base, &crate::theme::metrics(cx))
            .child(
                div()
                    .debug_selector(|| "stat-row-label".into())
                    .min_w_0()
                    .text_color(palette.text)
                    .child(label),
            )
            .child(
                div()
                    .debug_selector(|| "stat-row-value".into())
                    .flex_none()
                    .font_features(tabular_figures())
                    .text_color(palette.text_secondary)
                    .child(value),
            )
    }
}

#[cfg(test)]
#[path = "stat_row_tests.rs"]
mod tests;
