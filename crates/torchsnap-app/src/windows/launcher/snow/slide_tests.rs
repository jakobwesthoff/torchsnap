// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const HALF: f32 = 340.0;

fn at(seconds: f32) -> Vec<Strip> {
    strips(seconds, HALF, Noise::new(7))
}

#[test]
fn the_snow_starts_whole_and_in_its_place() {
    for strip in at(0.0) {
        assert_eq!(strip.away, 0.0);
        assert_eq!(strip.opacity, 1.0);
    }
}

#[test]
fn the_strips_cover_what_is_left_of_the_half_without_gap_or_overlap() {
    for seconds in [0.0, 0.2, 0.4, 0.5, 0.53] {
        let strips = at(seconds);
        for pair in strips.windows(2) {
            assert!((pair[0].from_side + pair[0].width - pair[1].from_side).abs() < 0.001);
        }
        let last = strips.last().expect("snow is left");
        let inner_end = HALF - PULL * seconds * seconds;
        assert!((last.from_side + last.width - inner_end).abs() < 0.001);
    }
}

#[test]
fn on_the_card_the_snow_stays_level_and_beside_it_tips_down() {
    for strip in at(SECONDS / 2.0) {
        if strip.from_side >= 0.0 {
            assert_eq!(strip.down, 0.0);
        } else {
            assert!(strip.down > 0.0, "{strip:?}");
        }
    }
}

#[test]
fn the_snow_fades_towards_the_window_side() {
    let strips = at(SECONDS / 2.0);
    assert!(
        strips
            .windows(2)
            .all(|pair| pair[0].opacity <= pair[1].opacity)
    );
    assert!(strips[0].opacity < 0.05);
}

#[test]
fn the_figure_is_bare_before_the_slide_is_over() {
    assert_eq!(left_on_figure(0.0), 1.0);
    assert!(left_on_figure(0.1) < left_on_figure(0.05));
    assert_eq!(left_on_figure(SECONDS / 2.0), 0.0);
}

#[test]
fn nothing_is_left_at_the_end() {
    assert_eq!(at(SECONDS), []);
}
