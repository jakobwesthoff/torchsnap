// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const FRAME: f32 = 1.0 / 30.0;

#[test]
fn the_edge_stays_below_a_card_that_keeps_its_height() {
    let mut edge = LowerEdge::below(250.0);
    assert_eq!(edge.follow(250.0, 0.0), 250.0 + BELOW_CARD);
    assert_eq!(edge.follow(250.0, 7.0), 250.0 + BELOW_CARD);
}

#[test]
fn the_edge_glides_to_a_card_of_another_height() {
    for (from, to) in [(250.0, 600.0), (600.0, 250.0)] {
        let mut edge = LowerEdge::below(from);
        let mut left = (to - from).abs();
        for frame in 1..=30 {
            let y = edge.follow(to, frame as f32 * FRAME);
            let still_left = (to + BELOW_CARD - y).abs();
            assert!(still_left < left, "frame {frame} moves on");
            assert!(left - still_left < 40.0, "frame {frame} jumps");
            left = still_left;
        }
        assert!(left < 20.0, "{left} points left after a second");
    }
}

#[test]
fn the_way_does_not_depend_on_the_frame_rate() {
    let mut often = LowerEdge::below(250.0);
    let mut once = LowerEdge::below(250.0);
    for frame in 1..=6 {
        often.follow(600.0, frame as f32 * FRAME);
    }
    let (often, once) = (often.follow(600.0, 0.2), once.follow(600.0, 0.2));
    assert!((often - once).abs() < 0.01, "{often} and {once}");
}
