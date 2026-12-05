// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext};

use super::*;
use crate::test_support::{laid_out_height, probe};

#[gpui::test]
fn a_row_stand_in_takes_the_rows_height(cx: &mut TestAppContext) {
    for height in [56.0, 76.0, 96.0] {
        let laid = laid_out_height(cx, move || {
            PlaceholderRow::new("row", height).into_any_element()
        });
        assert_eq!(laid, height);
    }
}

#[gpui::test]
fn a_cell_stand_in_takes_the_cells_box(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, move || {
        div()
            .flex()
            .child(
                div()
                    .debug_selector(|| "cell".into())
                    .child(PlaceholderCell::new("cell", (65.6, 49.2))),
            )
            .into_any_element()
    });
    let bounds = cx.debug_bounds("cell").expect("laid out");
    assert!((f32::from(bounds.size.width) - 65.6).abs() < 0.5);
    assert!((f32::from(bounds.size.height) - 49.2).abs() < 0.5);
}
