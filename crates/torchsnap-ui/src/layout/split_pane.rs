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
mod tests {
    use gpui::{IntoElement, TestAppContext, div, px};

    use super::*;
    use crate::test_support::probe;

    fn pane(selector: &'static str) -> gpui::Div {
        div().debug_selector(move || selector.into()).size_full()
    }

    fn widths(cx: &mut TestAppContext, share: SplitShare) -> (f32, f32) {
        let (_, cx) = probe(cx, move || {
            div()
                .h(px(120.))
                .child(SplitPane::new(
                    "split",
                    share,
                    pane("first"),
                    pane("second"),
                ))
                .into_any_element()
        });
        let first = cx.debug_bounds("first").expect("laid out");
        let second = cx.debug_bounds("second").expect("laid out");
        (f32::from(first.size.width), f32::from(second.size.width))
    }

    #[gpui::test]
    fn the_first_pane_takes_its_share_and_the_second_the_rest(cx: &mut TestAppContext) {
        // The probe lays out at the card's 680 points.
        for (share, first) in [
            (SplitShare::Third, 680.0 / 3.0),
            (SplitShare::TwoFifths, 272.0),
            (SplitShare::Half, 340.0),
        ] {
            let (laid_first, laid_second) = widths(cx, share);
            assert!((laid_first - first).abs() < 0.5, "{share:?}: {laid_first}");
            assert!(
                (laid_second - (680.0 - first - SplitPane::DIVIDER)).abs() < 0.5,
                "{share:?}: {laid_second}"
            );
        }
    }

    #[gpui::test]
    fn both_panes_take_the_split_panes_height(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            div()
                .h(px(120.))
                .child(SplitPane::new(
                    "split",
                    SplitShare::Half,
                    pane("first"),
                    pane("second"),
                ))
                .into_any_element()
        });
        for selector in ["first", "second"] {
            let bounds = cx.debug_bounds(selector).expect("laid out");
            assert_eq!(f32::from(bounds.size.height), 120.0, "{selector}");
        }
    }
}
