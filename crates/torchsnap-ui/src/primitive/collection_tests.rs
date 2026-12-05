// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Every line of `lines` with its top, for the short collections of these
/// tests.
fn all(lines: &Lines) -> Vec<(Line, f32)> {
    (0..lines.count())
        .map(|line| (lines.line(line), lines.line_top(line)))
        .collect()
}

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
        all(&lines),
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
        all(&lines),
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
fn a_grid_fills_its_rows_and_ends_with_the_rest() {
    let lines = lines(5, 3, &[], 40.0, 28.0);
    assert_eq!(
        all(&lines),
        [(Line::Row(0..3), 0.0), (Line::Row(3..5), 40.0)]
    );
    assert_eq!(lines.height, 80.0);
}

#[test]
fn a_section_past_the_end_has_no_header() {
    let lines = lines(2, 1, &[section(5)], 20.0, 28.0);
    assert_eq!(
        all(&lines),
        [(Line::Row(0..1), 0.0), (Line::Row(1..2), 20.0)]
    );
}

#[test]
fn a_row_lies_at_its_index_times_the_row_height_however_far_down() {
    // The longest list of 23.7 point rows the host takes: 707 899 rows,
    // just under 2^24 points. Summed in `f32`, the tops drift by
    // thousands of points before the end.
    let row_height = 23.7_f32;
    let lines = lines(707_899, 1, &[], row_height, 28.0);
    let expected = 707_899.0 * f64::from(row_height);
    assert!(
        (f64::from(lines.height) - expected).abs() <= 2.0,
        "{} for {expected}",
        lines.height
    );
    let at = 8_000_000.0_f32;
    let row = (f64::from(at) / f64::from(row_height)).floor() as u32;
    assert_eq!(
        lines.visible_items(at, 100.0).start,
        row,
        "the row at {at} points"
    );
}

#[test]
fn a_collection_of_any_length_keeps_only_its_stretches() {
    let lines = lines(u32::MAX, 1, &[], 16.0, 28.0);
    assert_eq!(lines.stretches.len(), 1);
    assert_eq!(lines.count(), u32::MAX as usize);
    let last = lines.line_of_item(u32::MAX - 1).expect("the last row");
    assert_eq!(lines.line(last), Line::Row(u32::MAX - 1..u32::MAX));
    assert_eq!(lines.line_of_item(u32::MAX), None);
}

#[test]
fn the_line_of_an_item_counts_the_headers_above_it() {
    // Header 0, rows 0 and 1, header 1, rows 2 and 3.
    let lines = lines(4, 1, &[section(0), section(2)], 20.0, 28.0);
    let found: Vec<Option<usize>> = (0..5).map(|item| lines.line_of_item(item)).collect();
    assert_eq!(found, [Some(1), Some(2), Some(4), Some(5), None]);
    let headers: Vec<bool> = (0..6).map(|line| lines.is_header(line)).collect();
    assert_eq!(headers, [true, false, false, true, false, false]);
}

#[test]
fn a_section_that_does_not_start_after_the_one_before_has_no_header() {
    let lines = lines(6, 1, &[section(3), section(2), section(3)], 20.0, 28.0);
    let rows: Vec<Line> = all(&lines).into_iter().map(|(line, _)| line).collect();
    assert_eq!(
        rows,
        [
            Line::Row(0..1),
            Line::Row(1..2),
            Line::Row(2..3),
            Line::Header(0),
            Line::Row(3..4),
            Line::Row(4..5),
            Line::Row(5..6),
        ]
    );
}

#[test]
fn only_the_lines_near_the_viewport_are_in_view() {
    // 1 000 rows of 20 points; a 100 point viewport scrolled to row 500.
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    let in_view = lines.in_view(10_000.0, 100.0);
    // The overscan of 200 points reaches 10 rows above and below.
    assert_eq!(in_view, 490..515);
}

#[test]
fn the_top_of_the_list_is_in_view_before_the_first_layout() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.in_view(0.0, 0.0), 0..10);
}

#[test]
fn the_visible_items_are_the_rows_in_the_viewport_without_the_overscan() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.visible_items(10_000.0, 100.0), 500..505);
    // Scrolled half a row further, a sixth row reaches into the bottom.
    assert_eq!(lines.visible_items(10_010.0, 100.0), 500..506);
}

#[test]
fn no_item_is_visible_before_the_first_layout() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.visible_items(0.0, 0.0), 0..0);
}

#[test]
fn a_row_below_the_viewport_comes_in_at_the_bottom() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    // Row 10 spans 200 to 220; a 100 point viewport ends with it at 120.
    assert_eq!(lines.scroll_to_show(10, 0.0, 100.0), Some(120.0));
}

#[test]
fn a_row_above_the_viewport_comes_in_at_the_top() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(2, 100.0, 100.0), Some(40.0));
}

#[test]
fn a_row_in_view_keeps_the_offset() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(3, 0.0, 100.0), None);
}

#[test]
fn the_first_row_of_a_section_comes_in_with_its_header() {
    // The second section's header sits at 68, its first row at 96.
    let lines = lines(4, 1, &[section(0), section(2)], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(2, 100.0, 40.0), Some(68.0));
}

#[test]
fn a_cell_scrolls_its_grid_row_into_view_with_the_rows_bottom_flush() {
    // Rows of three cells, 40 points high: cell 7 sits in the third row,
    // from 80 to 120, which ends a 60 point viewport scrolled to 60.
    let lines = lines(9, 3, &[], 40.0, 28.0);
    assert_eq!(lines.scroll_to_show(7, 0.0, 60.0), Some(60.0));
}

#[test]
fn a_row_below_comes_in_with_its_bottom_flush_and_the_top_row_cut() {
    // Row 10 ends at 220; a 90 point viewport ends there from 130 on,
    // halfway through row 6.
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(10, 0.0, 90.0), Some(130.0));
}

#[test]
fn the_last_row_comes_in_flush_with_the_bottom() {
    // Ten rows of 20 end at 200, the end of a 90 point viewport at 110.
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(9, 0.0, 90.0), Some(110.0));
}

#[test]
fn a_row_taller_than_the_viewport_comes_in_at_its_top() {
    // Row 5 spans 100 to 120; a 10 point viewport shows its top.
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.scroll_to_show(5, 0.0, 10.0), Some(100.0));
}

// =========================================================
// Scrolling by lines
// =========================================================

// Ten rows of 20 points in a 90 point viewport: the content is 200 points
// high and scrolls from 0 to 110. Rests with the top line whole lie on
// the row tops, rests with the bottom line whole 10 points past them.

#[test]
fn a_step_down_rests_with_the_bottom_line_whole() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    // From 0, row 4 is cut at the bottom: the first step makes it whole.
    assert_eq!(lines.step(0.0, 1, 90.0), 10.0);
    // From there on, each step brings in the next row whole.
    assert_eq!(lines.step(10.0, 1, 90.0), 30.0);
    assert_eq!(lines.step(10.0, 3, 90.0), 70.0);
}

#[test]
fn a_step_down_from_a_rest_with_the_top_line_whole_completes_the_bottom_line() {
    // At 20 the viewport ends at 110, halfway through row 5.
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.step(20.0, 1, 90.0), 30.0);
    assert_eq!(lines.step(20.0, 2, 90.0), 50.0);
}

#[test]
fn a_step_up_rests_with_the_top_line_whole() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    // At 100 the top row is whole: the step goes to the row above.
    assert_eq!(lines.step(100.0, -1, 90.0), 80.0);
    assert_eq!(lines.step(100.0, -3, 90.0), 40.0);
}

#[test]
fn a_step_up_from_a_rest_with_the_bottom_line_whole_completes_the_top_line() {
    // At 30 the viewport starts halfway through row 1; at the end, 110,
    // halfway through row 5.
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.step(30.0, -1, 90.0), 20.0);
    assert_eq!(lines.step(30.0, -2, 90.0), 0.0);
    assert_eq!(lines.step(110.0, -1, 90.0), 100.0);
}

#[test]
fn the_list_ends_with_its_last_line_flush_and_starts_with_its_first() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.step(0.0, 50, 90.0), 110.0);
    assert_eq!(lines.step(110.0, 1, 90.0), 110.0);
    assert_eq!(lines.step(110.0, -50, 90.0), 0.0);
    assert_eq!(lines.step(0.0, -1, 90.0), 0.0);
    // No room is left under the last row.
    assert_eq!(lines.step(0.0, 50, 90.0) + 90.0, lines.height);
}

#[test]
fn a_step_of_no_lines_stays() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.step(30.0, 0, 90.0), 30.0);
    assert_eq!(lines.step(20.0, 0, 90.0), 20.0);
}

#[test]
fn in_a_viewport_of_whole_rows_both_kinds_of_rest_are_the_row_tops() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.step(0.0, 1, 100.0), 20.0);
    assert_eq!(lines.step(20.0, 3, 100.0), 80.0);
    assert_eq!(lines.step(80.0, -2, 100.0), 40.0);
    assert_eq!(lines.step(0.0, 50, 100.0), 100.0);
    assert_eq!(lines.step(100.0, -1, 100.0), 80.0);
}

#[test]
fn a_section_title_is_a_line_of_its_own_in_both_directions() {
    // Lines at 0 (title), 28, 48, 68 (title), 96 and 116, ending at 136;
    // a 50 point viewport scrolls from 0 to 86.
    let lines = lines(4, 1, &[section(0), section(2)], 20.0, 28.0);
    // Down: the row at 48 ends at 68, the second title at 96, the rows
    // at 116 and 136.
    assert_eq!(lines.step(0.0, 1, 50.0), 18.0);
    assert_eq!(lines.step(18.0, 1, 50.0), 46.0);
    assert_eq!(lines.step(46.0, 1, 50.0), 66.0);
    assert_eq!(lines.step(66.0, 1, 50.0), 86.0);
    // Up from the end: the second title is cut at the top, and comes in
    // whole first.
    assert_eq!(lines.step(86.0, -1, 50.0), 68.0);
    assert_eq!(lines.step(68.0, -1, 50.0), 48.0);
    // From 18 the first title is cut at the top.
    assert_eq!(lines.step(18.0, -1, 50.0), 0.0);
}

#[test]
fn a_grid_steps_by_its_rows_in_both_directions() {
    // Rows at 0, 40 and 80, ending at 120; a 60 point viewport scrolls
    // from 0 to 60.
    let lines = lines(9, 3, &[], 40.0, 28.0);
    assert_eq!(lines.step(0.0, 1, 60.0), 20.0);
    assert_eq!(lines.step(20.0, 1, 60.0), 60.0);
    assert_eq!(lines.step(0.0, 5, 60.0), 60.0);
    assert_eq!(lines.step(60.0, -1, 60.0), 40.0);
    assert_eq!(lines.step(40.0, -1, 60.0), 0.0);
}

/// Ctrl+D and Ctrl+U move by half the rows the viewport holds whole,
/// rounded down and at least one; a cut row does not count.
#[test]
fn half_a_page_is_half_the_whole_rows_in_view_and_at_least_one() {
    let list = lines(100, 1, &[], 20.0, 28.0);
    let halves: Vec<i32> = [0.0, 30.0, 39.0, 40.0, 100.0, 110.0, 120.0]
        .map(|viewport| list.half_page(viewport))
        .into();
    assert_eq!(halves, [1, 1, 1, 1, 2, 2, 3]);
    // A grid's rows are its cells' height.
    let grid = lines(90, 3, &[], 40.0, 28.0);
    assert_eq!(grid.half_page(170.0), 2);
    // A grid before its layout has rows of no height.
    let unlaid = lines(0, 1, &[], 0.0, 28.0);
    assert_eq!(unlaid.half_page(100.0), 1);
}

#[test]
fn a_list_that_fits_does_not_step() {
    let short = lines(3, 1, &[], 20.0, 28.0);
    assert_eq!(short.step(0.0, 1, 100.0), 0.0);
    assert_eq!(short.nearest_stop(0.0, 100.0), 0.0);
    let empty = lines(0, 1, &[], 20.0, 28.0);
    assert_eq!(empty.step(0.0, 1, 100.0), 0.0);
    assert_eq!(empty.nearest_stop(0.0, 100.0), 0.0);
}

#[test]
fn a_line_taller_than_the_viewport_rests_at_its_top_and_then_at_its_bottom() {
    // Three rows of 20 in a 10 point viewport, which scrolls to 50.
    let lines = lines(3, 1, &[], 20.0, 28.0);
    assert_eq!(lines.step(0.0, 1, 10.0), 10.0);
    assert_eq!(lines.step(10.0, 1, 10.0), 20.0);
    assert_eq!(lines.step(20.0, 1, 10.0), 30.0);
    assert_eq!(lines.step(0.0, 9, 10.0), 50.0);
    // Up, each rests at its top.
    assert_eq!(lines.step(50.0, -1, 10.0), 40.0);
    assert_eq!(lines.step(40.0, -1, 10.0), 20.0);
}

// =========================================================
// Resting without a direction
// =========================================================

#[test]
fn an_offset_between_rows_rests_at_the_nearest_row_top() {
    let lines = lines(1_000, 1, &[], 20.0, 28.0);
    assert_eq!(lines.nearest_stop(29.0, 100.0), 20.0);
    assert_eq!(lines.nearest_stop(31.0, 100.0), 40.0);
    assert_eq!(lines.nearest_stop(-5.0, 100.0), 0.0);
}

#[test]
fn an_offset_near_the_end_rests_no_further_than_the_flush_end() {
    // Ten rows of 20 in a 90 point viewport end at 110.
    let lines = lines(10, 1, &[], 20.0, 28.0);
    assert_eq!(lines.nearest_stop(108.0, 90.0), 100.0);
    assert_eq!(lines.nearest_stop(112.0, 90.0), 110.0);
    assert_eq!(lines.nearest_stop(500.0, 90.0), 110.0);
}

// Ten rows of 20 points in a 95 point viewport: rests with the bottom
// line whole lie 5 points past the row tops, the end at 105.

#[test]
fn the_rest_a_step_left_stays_in_the_next_frames() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    let left = Rest {
        offset: 25.0,
        viewport: 95.0,
    };
    assert_eq!(lines.rest_at(25.0, 95.0, Some(left)), 25.0);
    let end = Rest {
        offset: 105.0,
        viewport: 95.0,
    };
    assert_eq!(lines.rest_at(105.0, 95.0, Some(end)), 105.0);
}

#[test]
fn an_offset_no_step_left_goes_to_the_nearest_line_top() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    // A dragged scrollbar left 25 or 33, or nothing remembers a rest.
    assert_eq!(lines.rest_at(25.0, 95.0, None), 20.0);
    let left = Rest {
        offset: 25.0,
        viewport: 95.0,
    };
    assert_eq!(lines.rest_at(33.0, 95.0, Some(left)), 40.0);
}

#[test]
fn a_rest_in_a_viewport_of_another_height_goes_to_the_nearest_line_top() {
    let lines = lines(10, 1, &[], 20.0, 28.0);
    let left = Rest {
        offset: 25.0,
        viewport: 95.0,
    };
    assert_eq!(lines.rest_at(25.0, 90.0, Some(left)), 20.0);
}

#[test]
fn a_rest_that_new_lines_do_not_have_goes_to_the_nearest_line_top() {
    // 25 was a rest of ten rows; the lines at 0, 28, 48, 68, 96 and 116
    // have none there in a 95 point viewport.
    let lines = lines(4, 1, &[section(0), section(2)], 20.0, 28.0);
    let left = Rest {
        offset: 25.0,
        viewport: 95.0,
    };
    assert_eq!(lines.rest_at(25.0, 95.0, Some(left)), 28.0);
}

#[test]
fn a_rest_the_new_lines_still_have_stays() {
    // Rows added below leave the rest at 25 a rest: row 5 still ends at
    // 120, the end of the viewport.
    let lines = lines(20, 1, &[], 20.0, 28.0);
    let left = Rest {
        offset: 25.0,
        viewport: 95.0,
    };
    assert_eq!(lines.rest_at(25.0, 95.0, Some(left)), 25.0);
}

// =========================================================
// Which deltas scroll the rows
// =========================================================

/// A delta as whether it counts pixels, and its x and y.
fn parts(delta: Option<ScrollDelta>) -> Option<(bool, f32, f32)> {
    delta.map(|delta| match delta {
        ScrollDelta::Pixels(p) => (true, f32::from(p.x), f32::from(p.y)),
        ScrollDelta::Lines(l) => (false, l.x, l.y),
    })
}

fn pixels(x: f32, y: f32) -> ScrollDelta {
    ScrollDelta::Pixels(point(px(x), px(y)))
}

#[test]
fn a_mostly_vertical_delta_scrolls_the_rows_of_any_list() {
    for scroll_x in [false, true] {
        assert_eq!(
            parts(rows_delta(pixels(3.0, -10.0), scroll_x)),
            Some((true, 0.0, -10.0))
        );
    }
    let lines = ScrollDelta::Lines(point(0.0, -2.0));
    assert_eq!(parts(rows_delta(lines, false)), Some((false, 0.0, -2.0)));
}

#[test]
fn a_mostly_sideways_delta_is_left_to_a_list_that_scrolls_sideways() {
    assert_eq!(parts(rows_delta(pixels(-30.0, 4.0), true)), None);
    assert_eq!(parts(rows_delta(pixels(-30.0, 0.0), true)), None);
}

#[test]
fn a_list_that_does_not_scroll_sideways_takes_a_sideways_delta_for_its_rows() {
    assert_eq!(
        parts(rows_delta(pixels(-30.0, 0.0), false)),
        Some((true, 0.0, -30.0))
    );
}

#[test]
fn an_empty_delta_scrolls_nothing() {
    assert_eq!(parts(rows_delta(pixels(0.0, 0.0), false)), None);
}

#[test]
fn a_viewport_shows_the_rows_that_fit_whole() {
    assert_eq!(whole_rows(50.0, 310.0), 6, "6.2 natural rows show 6");
    assert_eq!(whole_rows(50.0, 349.0), 6);
}

#[test]
fn an_exact_fit_shows_every_row_whole_even_when_the_division_falls_short() {
    assert_eq!(whole_rows(50.0, 300.0), 6);
    // Rows a hair taller than a third of the viewport, as a width divided
    // into columns leaves them, still count as 3. A plain floor shows 2.
    assert_eq!(whole_rows(100.0 / 3.0 + 0.001, 100.0), 3);
    assert_eq!(
        whole_rows(34.0, 100.0),
        2,
        "a whole point short is not a fit"
    );
}

#[test]
fn a_viewport_shorter_than_a_row_shows_one_row_and_divides_by_nothing() {
    assert_eq!(whole_rows(50.0, 20.0), 1);
    assert_eq!(whole_rows(50.0, 0.0), 1);
    assert_eq!(whole_rows(0.0, 100.0), 1, "a row without height is one row");
    assert_eq!(grid_pitch(50.0, 0.0), 50.0);
}

#[test]
fn the_pitch_spreads_the_leftover_height_over_the_rows() {
    // 6.2 rows of 50: the 10 spare points go to the 6 rows.
    assert!((grid_pitch(50.0, 310.0) - 310.0 / 6.0).abs() < 1e-4);
    assert_eq!(grid_pitch(50.0, 300.0), 50.0, "an exact fit adds nothing");
}

#[test]
fn a_viewport_shorter_than_a_row_keeps_the_natural_pitch() {
    assert_eq!(grid_pitch(50.0, 20.0), 50.0);
}
