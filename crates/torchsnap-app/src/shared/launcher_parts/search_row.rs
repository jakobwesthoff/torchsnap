// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The search row at the top of the card (`Launcher.tsx`): magnifier, the
//! input, and the Escape pill.

use gpui::{AnyElement, App, Div, Stateful, Window, div, prelude::*, px, svg};

use super::KeyBindingPill;
use crate::shared::launcher_parts::slots::KeyCombo;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::theme;

/// The slot of the Escape pill. The pill's caps are drawn text no reader
/// sees, so the group says what the key does, as the footer's hints do.
fn escape_hint() -> Stateful<Div> {
    Accessible::labelled(Role::Group, "Escape, Close").apply(div().id("search-row-escape"))
}

#[derive(IntoElement)]
pub struct SearchRow {
    input: AnyElement,
    pill_anchor_from_right: Option<f32>,
}

impl SearchRow {
    /// `py-4` around the input's 28 px line.
    pub const HEIGHT: f32 = 16.0 + 28.0 + 16.0;

    /// Half the Escape pill's width (about 15.2) plus the row's 20 px
    /// right padding.
    const PILL_CENTER_FROM_RIGHT: f32 = 35.2;

    /// `input` is the text field; the row gives it 18/28 text.
    pub fn new(input: impl IntoElement) -> Self {
        Self {
            input: input.into_any_element(),
            pill_anchor_from_right: None,
        }
    }

    /// Centres the Escape pill under a point this far from the row's right
    /// edge, as far as the row's padding allows. The sidekick mascot
    /// stands on the pill this way.
    pub fn pill_anchor_from_right(mut self, anchor: Option<f32>) -> Self {
        self.pill_anchor_from_right = anchor;
        self
    }
}

impl RenderOnce for SearchRow {
    /// `flex items-center gap-3 px-5 py-4`.
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let pill_margin = self
            .pill_anchor_from_right
            .map(|anchor| (anchor - Self::PILL_CENTER_FROM_RIGHT).max(0.0));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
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
            .child(
                escape_hint()
                    .flex_none()
                    .when_some(pill_margin, |pill, margin| pill.mr(px(margin)))
                    .child(KeyBindingPill::new(&KeyCombo {
                        modifiers: Vec::new(),
                        key: "Escape",
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Element, TestAppContext, accesskit::Node};

    use super::*;
    use torchsnap_ui::test_support::laid_out_height;

    #[test]
    fn the_escape_pill_is_a_group_that_says_what_the_key_does() {
        let hint = escape_hint();
        assert_eq!(Element::a11y_role(&hint), Some(Role::Group));
        let mut node = Node::new(Role::Group);
        Element::write_a11y_info(&hint, &mut node);
        assert_eq!(node.label(), Some("Escape, Close"));
    }

    #[gpui::test]
    fn the_row_is_as_high_as_its_padded_line(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || SearchRow::new("Safari").into_any_element());
        assert_eq!(height, SearchRow::HEIGHT);
        let sidekick = laid_out_height(cx, || {
            SearchRow::new("Safari")
                .pill_anchor_from_right(Some(48.0))
                .into_any_element()
        });
        assert_eq!(sidekick, SearchRow::HEIGHT);
    }
}
