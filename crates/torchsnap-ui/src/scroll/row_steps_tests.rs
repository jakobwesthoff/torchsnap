// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{point, px};

use super::*;

const ROW: f32 = 20.0;

/// A trackpad's delta of `down` points towards the end of the list. GPUI
/// counts a scroll towards the end as negative.
fn pixels(down: f32) -> ScrollDelta {
    ScrollDelta::Pixels(point(px(0.0), px(-down)))
}

/// A wheel's delta of `down` lines towards the end of the list.
fn lines(down: f32) -> ScrollDelta {
    ScrollDelta::Lines(point(0.0, -down))
}

#[test]
fn pixels_short_of_a_row_move_nothing_until_they_add_up_to_one() {
    let mut steps = RowSteps::default();
    assert_eq!(steps.take(pixels(8.0), ROW, TouchPhase::Moved), 0);
    assert_eq!(steps.take(pixels(8.0), ROW, TouchPhase::Moved), 0);
    assert_eq!(steps.take(pixels(8.0), ROW, TouchPhase::Moved), 1);
    // The 4 points past the row stay for the next event.
    assert_eq!(steps.take(pixels(16.0), ROW, TouchPhase::Moved), 1);
}

#[test]
fn a_fast_swipe_moves_several_rows_and_keeps_the_rest() {
    let mut steps = RowSteps::default();
    assert_eq!(steps.take(pixels(70.0), ROW, TouchPhase::Moved), 3);
    assert_eq!(steps.take(pixels(10.0), ROW, TouchPhase::Moved), 1);
}

#[test]
fn pixels_towards_the_start_move_rows_back() {
    let mut steps = RowSteps::default();
    assert_eq!(steps.take(pixels(-12.0), ROW, TouchPhase::Moved), 0);
    assert_eq!(steps.take(pixels(-12.0), ROW, TouchPhase::Moved), -1);
}

#[test]
fn a_wheel_moves_one_row_per_line() {
    let mut steps = RowSteps::default();
    assert_eq!(steps.take(lines(1.0), ROW, TouchPhase::Moved), 1);
    assert_eq!(steps.take(lines(3.0), ROW, TouchPhase::Moved), 3);
    assert_eq!(steps.take(lines(-2.0), ROW, TouchPhase::Moved), -2);
}

#[test]
fn a_fine_wheel_adds_up_its_parts_of_a_line() {
    let mut steps = RowSteps::default();
    for _ in 0..3 {
        assert_eq!(steps.take(lines(0.25), ROW, TouchPhase::Moved), 0);
    }
    assert_eq!(steps.take(lines(0.25), ROW, TouchPhase::Moved), 1);
}

#[test]
fn turning_back_drops_what_the_other_way_had_gathered() {
    let mut steps = RowSteps::default();
    assert_eq!(steps.take(pixels(18.0), ROW, TouchPhase::Moved), 0);
    // Without the drop, 18 down and 6 up would leave 12 down.
    assert_eq!(steps.take(pixels(-6.0), ROW, TouchPhase::Moved), 0);
    assert_eq!(steps.take(pixels(-14.0), ROW, TouchPhase::Moved), -1);
}

#[test]
fn a_new_gesture_starts_from_nothing() {
    let mut steps = RowSteps::default();
    assert_eq!(steps.take(pixels(18.0), ROW, TouchPhase::Moved), 0);
    assert_eq!(steps.take(pixels(4.0), ROW, TouchPhase::Started), 0);
}

#[test]
fn a_tenth_of_a_row_ten_times_is_a_row() {
    // Sums of float tenths land a hair under 1.
    let mut steps = RowSteps::default();
    let moved: i32 = (0..10)
        .map(|_| steps.take(pixels(ROW / 10.0), ROW, TouchPhase::Moved))
        .sum();
    assert_eq!(moved, 1);
}

#[test]
fn a_sideways_delta_moves_no_row() {
    let mut steps = RowSteps::default();
    let sideways = ScrollDelta::Pixels(point(px(-40.0), px(0.0)));
    assert_eq!(steps.take(sideways, ROW, TouchPhase::Moved), 0);
}
