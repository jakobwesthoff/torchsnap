// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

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
