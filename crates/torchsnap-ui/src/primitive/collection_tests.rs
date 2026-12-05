// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn section(first: u32) -> Section {
    Section {
        title: torchsnap_ui_kit::text::Line::new(format!("from {first}"))
            .expect("a section title fits"),
        first,
    }
}

#[test]
fn a_list_without_sections_is_one_line_per_row() {
    let lines = lines(3, 1, &[], 20.0, 28.0);
    assert_eq!(
        lines.lines,
        [
            (Line::Row(0..1), 0.0),
            (Line::Row(1..2), 20.0),
            (Line::Row(2..3), 40.0)
        ]
    );
    assert_eq!(lines.height, 60.0);
}

#[test]
fn a_section_header_sits_above_its_first_row() {
    let lines = lines(4, 1, &[section(0), section(2)], 20.0, 28.0);
    assert_eq!(
        lines.lines,
        [
            (Line::Header(0), 0.0),
            (Line::Row(0..1), 28.0),
            (Line::Row(1..2), 48.0),
            (Line::Header(1), 68.0),
            (Line::Row(2..3), 96.0),
            (Line::Row(3..4), 116.0),
        ]
    );
    assert_eq!(lines.height, 136.0);
}

#[test]
fn a_grid_row_never_holds_two_sections() {
    // Five items in rows of three, a section starting at the fourth.
    let lines = lines(5, 3, &[section(0), section(3)], 40.0, 28.0);
    let rows: Vec<&Line> = lines.lines.iter().map(|(line, _)| line).collect();
    assert_eq!(
        rows,
        [
            &Line::Header(0),
            &Line::Row(0..3),
            &Line::Header(1),
            &Line::Row(3..5)
        ]
    );
}

#[test]
fn a_section_past_the_end_has_no_header() {
    let lines = lines(2, 1, &[section(5)], 20.0, 28.0);
    assert_eq!(lines.lines.len(), 2);
}

#[test]
fn only_the_lines_near_the_viewport_are_in_view() {
    // 1 000 rows of 20 points; a 100 point viewport scrolled to row 500.
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    let in_view = lines.in_view(10_000.0, 100.0, |_| 20.0);
    // The overscan of 200 points reaches 10 rows above and below.
    assert_eq!(in_view, 490..515);
}

#[test]
fn the_top_of_the_list_is_in_view_before_the_first_layout() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.in_view(0.0, 0.0, |_| 20.0), 0..10);
}

#[test]
fn the_visible_items_are_the_rows_in_the_viewport_without_the_overscan() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.visible_items(10_000.0, 100.0, |_| 20.0), 500..505);
    // Scrolled half a row further, a sixth row reaches into the bottom.
    assert_eq!(lines.visible_items(10_010.0, 100.0, |_| 20.0), 500..506);
}

#[test]
fn no_item_is_visible_before_the_first_layout() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.visible_items(0.0, 0.0, |_| 20.0), 0..0);
}

#[test]
fn a_row_below_the_viewport_comes_in_at_the_bottom() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    // Row 10 spans 200 to 220; a 100 point viewport ends with it at 120.
    assert_eq!(lines.scroll_to_show(10, 0.0, 100.0, 20.0), Some(120.0));
}

#[test]
fn a_row_above_the_viewport_comes_in_at_the_top() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(2, 100.0, 100.0, 20.0), Some(40.0));
}

#[test]
fn a_row_in_view_keeps_the_offset() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(3, 0.0, 100.0, 20.0), None);
}

#[test]
fn the_first_row_of_a_section_comes_in_with_its_header() {
    // The second section's header sits at 68, its first row at 96.
    let lines = lines(4, 1, &[section(0), section(2)], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(2, 100.0, 40.0, 20.0), Some(68.0));
}

#[test]
fn a_cell_scrolls_its_grid_row_into_view() {
    // Rows of three cells, 40 points high: cell 7 sits in the third row.
    let lines = lines(9, 3, &[], 40.0, 28.0);
    assert_eq!(lines.scroll_to_show(7, 0.0, 60.0, 40.0), Some(60.0));
}
