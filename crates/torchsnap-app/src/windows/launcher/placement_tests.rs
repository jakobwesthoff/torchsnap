// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::view_stops::ResultStops;
use super::*;

const HEADROOM: f64 = 181.9;
/// A card with the search row, a divider, five rows and the footer.
const CARD: f64 = 60.0 + 1.0 + 5.0 * 56.0 + 41.0;

fn frame_of(area: Rect, card_height: f64) -> Rect {
    let height = HEADROOM + card_height + 64.0;
    launcher_frame(area, 808.0, height, HEADROOM, card_height)
}

/// The card's top and bottom below the work area's top.
fn card_span(area: Rect, frame: Rect, card_height: f64) -> (f64, f64) {
    let top = area.top() - frame.top() + HEADROOM;
    (top, top + card_height)
}

#[test]
fn centres_horizontally_and_puts_the_card_at_a_quarter() {
    let area = Rect::new(1512.0, 70.0, 2560.0, 1345.0);
    let frame = launcher_frame(area, 808.0, 400.0, HEADROOM, 100.0);
    assert_eq!(frame.x, 1512.0 + (2560.0 - 808.0) / 2.0);
    // Card top = work top - 0.25 * 1345; the window starts 181.9 above.
    let card_top = area.top() - 0.25 * 1345.0;
    assert!((frame.top() - (card_top + HEADROOM)).abs() < 1e-9);
    assert_eq!(frame.height, 400.0);
}

#[test]
fn the_window_never_starts_above_the_work_area_while_the_card_fits() {
    // 0.25 * 600 = 150 is less than the 181.9 headroom.
    let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
    let frame = frame_of(area, 100.0);
    assert_eq!(frame.top(), area.top());
}

#[test]
fn the_card_top_is_a_quarter_down_but_at_least_the_headroom() {
    assert_eq!(card_top_below_work_top(1345.0, HEADROOM), 336.25);
    assert_eq!(card_top_below_work_top(600.0, HEADROOM), HEADROOM);
}

#[test]
fn the_largest_card_runs_from_its_top_to_the_bottom_margin() {
    assert_eq!(
        max_card_height(1000.0, HEADROOM),
        1000.0 - 250.0 - BOTTOM_MARGIN
    );
    assert_eq!(
        max_card_height(600.0, HEADROOM),
        600.0 - HEADROOM - BOTTOM_MARGIN
    );
    assert_eq!(max_card_height(100.0, HEADROOM), 0.0);
}

#[test]
fn the_rows_of_a_page_follow_the_work_area() {
    // Fixed part of the card: search 60, divider 1, footer 41.
    let fixed = 102.0;
    let table = [
        // (work height, rows)
        (1345.0, 8),
        (1080.0, 8),
        (900.0, 8),
        (800.0, 8),
        (768.0, 8),
        (720.0, 7),
        (600.0, 5),
        (540.0, 4),
        (400.0, 1),
        (50.0, 1),
    ];
    for (work_height, rows) in table {
        let room = max_card_height(work_height, HEADROOM);
        assert_eq!(
            ResultStops::rows_in((room - fixed) as f32).clamp(1, 8),
            rows,
            "work area {work_height} high"
        );
    }
}

#[test]
fn a_card_that_fits_keeps_the_quarter_placement() {
    let area = Rect::new(0.0, 0.0, 1440.0, 875.0);
    let frame = frame_of(area, CARD);
    let (top, bottom) = card_span(area, frame, CARD);
    assert!((top - 875.0 * 0.25).abs() < 1e-9);
    assert!(bottom <= 875.0 - BOTTOM_MARGIN);
}

#[test]
fn a_card_too_low_for_the_quarter_rule_moves_up_to_the_bottom_margin() {
    // 0.25 * 400 is under the headroom, and 4 rows end past the margin.
    let area = Rect::new(0.0, 0.0, 1000.0, 400.0);
    let card = 60.0 + 1.0 + 4.0 * 56.0;
    let frame = frame_of(area, card);
    let (top, bottom) = card_span(area, frame, card);
    assert!((bottom - (400.0 - BOTTOM_MARGIN)).abs() < 1e-9);
    assert!(top >= 0.0);
}

#[test]
fn the_card_top_never_leaves_the_work_area() {
    let area = Rect::new(0.0, 0.0, 1000.0, 200.0);
    let frame = frame_of(area, 500.0);
    let (top, _) = card_span(area, frame, 500.0);
    assert!(top.abs() < 1e-9);
}

#[test]
fn the_work_area_origin_shifts_the_frame() {
    let area = Rect::new(-1920.0, 25.0, 1920.0, 1055.0);
    let frame = frame_of(area, CARD);
    assert_eq!(frame.x, -1920.0 + (1920.0 - 808.0) / 2.0);
    let (top, _) = card_span(area, frame, CARD);
    assert!((top - 1055.0 * 0.25).abs() < 1e-9);
}
