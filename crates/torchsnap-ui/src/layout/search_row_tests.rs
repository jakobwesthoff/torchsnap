// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
