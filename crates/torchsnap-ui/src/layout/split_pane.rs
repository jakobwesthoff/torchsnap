// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Two panes side by side, such as a list and the detail of its selected
//! item, with a hairline between them. The first pane takes a fixed share
//! of the width; the second takes the rest. Each pane clips what does not
//! fit, so a pane that wants to scroll brings its own scrolled element.

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled,
    Window, div, px, relative,
};

use crate::theme;

/// The first pane's share of the width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitShare {
    Third,
    TwoFifths,
    Half,
}

impl SplitShare {
    /// The share as a fraction of the pane's width.
    pub fn fraction(self) -> f32 {
        match self {
            Self::Third => 1.0 / 3.0,
            Self::TwoFifths => 2.0 / 5.0,
            Self::Half => 1.0 / 2.0,
        }
    }
}

#[derive(IntoElement)]
pub struct SplitPane {
    id: ElementId,
    share: SplitShare,
    first: AnyElement,
    second: AnyElement,
}

impl SplitPane {
    /// The width of the line between the panes.
    pub const DIVIDER: f32 = 1.0;

    pub fn new(
        id: impl Into<ElementId>,
        share: SplitShare,
        first: impl IntoElement,
        second: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            share,
            first: first.into_any_element(),
            second: second.into_any_element(),
        }
    }
}

impl RenderOnce for SplitPane {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .id(self.id)
            .flex()
            .flex_row()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .w(relative(self.share.fraction()))
                    .h_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.first),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(Self::DIVIDER))
                    .h_full()
                    .bg(palette.border_divider),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.second),
            )
    }
}

#[cfg(test)]
#[path = "split_pane_tests.rs"]
mod tests;
