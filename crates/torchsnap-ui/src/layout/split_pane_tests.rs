// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
