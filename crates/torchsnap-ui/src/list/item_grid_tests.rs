// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext, div};

use super::*;
use crate::test_support::probe;

#[test]
fn a_cell_reads_as_its_title_with_its_row_and_column_and_place() {
    let cell = GridCell::new(11, (2, 3), "crab", div()).selected(true);
    assert_eq!(
        cell.accessible(1958),
        Accessible::labelled(Role::ListBoxOption, "crab, row 2, column 3")
            .in_set(12, 1958)
            .selected(true)
    );
}

#[gpui::test]
fn every_cell_takes_the_grids_box(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        let cells = (0..3).map(|index| {
            GridCell::new(
                index,
                (1, index + 1),
                "cell",
                div()
                    .debug_selector(move || format!("content-{index}"))
                    .size_full(),
            )
        });
        ItemGrid::new("grid", "Emoji", 3, (65.6, 65.6))
            .rows([GridRow::Cells(cells.collect())])
            .into_any_element()
    });
    let first = cx.debug_bounds("content-0").expect("laid out");
    let third = cx.debug_bounds("content-2").expect("laid out");
    // The content sits inside the selection ring's border.
    let inner = 65.6 - 2.0 * ItemGrid::SELECTION_RING;
    assert!((f32::from(first.size.width) - inner).abs() < 0.5);
    assert!((f32::from(first.size.height) - inner).abs() < 0.5);
    assert!((f32::from(third.origin.x - first.origin.x) - 2.0 * 65.6).abs() < 0.5);
}

#[gpui::test]
fn a_header_row_stands_between_cell_rows(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        let row = |row: usize| {
            GridRow::Cells(vec![GridCell::new(
                row,
                (row, 1),
                "cell",
                div()
                    .debug_selector(move || format!("row-{row}"))
                    .size_full(),
            )])
        };
        ItemGrid::new("grid", "Emoji", 2, (64., 64.))
            .rows([
                row(1),
                GridRow::Header(div().h(px(28.)).into_any_element()),
                row(2),
            ])
            .into_any_element()
    });
    let first = cx.debug_bounds("row-1").expect("laid out");
    let second = cx.debug_bounds("row-2").expect("laid out");
    assert!((f32::from(second.origin.y - first.origin.y) - (64.0 + 28.0)).abs() < 0.5);
}

#[gpui::test]
fn the_caption_is_one_line_high(cx: &mut TestAppContext) {
    let height = crate::test_support::laid_out_height(cx, || {
        GridCaption::new(":crab:")
            .title_matches(vec![1, 2])
            .subtitle("crab")
            .into_any_element()
    });
    assert_eq!(height, GridCaption::HEIGHT);
}
