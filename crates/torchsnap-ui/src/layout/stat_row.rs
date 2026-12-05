// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `StatRow` layout component: a label on the left, a value in
//! tabular figures on the right.

use std::sync::Arc;

use gpui::{
    App, FontFeatures, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, px,
};

use crate::theme;

#[derive(IntoElement)]
pub struct StatRow {
    label: SharedString,
    value: SharedString,
}

impl StatRow {
    pub const HEIGHT: f32 = 36.0;
    /// The space between the row's edge and its text.
    pub const PADDING_X: f32 = 16.0;

    /// `value` arrives formatted; the row never parses numbers.
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
        }
    }
}

/// Figures of equal width keep a column of values aligned as they change.
fn tabular_figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

impl RenderOnce for StatRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(Self::PADDING_X))
            .h(px(Self::HEIGHT))
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                div()
                    .debug_selector(|| "stat-row-label".into())
                    .text_color(palette.text_primary)
                    .child(self.label),
            )
            .child(
                div()
                    .debug_selector(|| "stat-row-value".into())
                    .flex_none()
                    .font_features(tabular_figures())
                    .text_color(palette.text_secondary)
                    .child(self.value),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext};

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    #[gpui::test]
    fn a_stat_row_has_its_fixed_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || StatRow::new("Gadgets", "12").into_any_element());
        assert_eq!(height, StatRow::HEIGHT);
    }

    #[gpui::test]
    fn the_label_sits_left_and_the_value_right(cx: &mut TestAppContext) {
        let (row, cx) = probe(cx, || StatRow::new("Gadgets", "12").into_any_element());
        let label = cx
            .debug_bounds("stat-row-label")
            .expect("the label is drawn");
        let value = cx
            .debug_bounds("stat-row-value")
            .expect("the value is drawn");
        assert_eq!(label.left() - row.left(), gpui::px(StatRow::PADDING_X));
        assert_eq!(row.right() - value.right(), gpui::px(StatRow::PADDING_X));
    }

    #[test]
    fn values_use_tabular_figures() {
        assert_eq!(
            tabular_figures().tag_value_list(),
            [("tnum".to_string(), 1)]
        );
    }
}
