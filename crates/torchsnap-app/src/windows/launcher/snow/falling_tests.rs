// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const NOISE_SEED: u32 = 3;

fn window() -> Size<Pixels> {
    size(px(808.0), px(796.0))
}

fn all(layer: Layer, seconds: f32) -> Vec<Flake> {
    let mut flakes = flakes(layer, seconds, Noise::new(NOISE_SEED), window());
    flakes.retain(Flake::can_be_seen);
    flakes
}

const FRONT: Layer = Layer::Front {
    card_top: px(180.0),
};

fn moments() -> impl Iterator<Item = f32> {
    (0..400).map(|n| n as f32 * 1.7)
}

#[test]
fn flakes_fade_towards_every_side_of_the_window() {
    for seconds in moments() {
        for flake in all(Layer::Back, seconds) {
            let to_side = flake
                .x
                .min(808.0 - flake.x)
                .min(flake.y)
                .min(796.0 - flake.y);
            assert!(to_side > 0.0, "{flake:?} is outside");
            assert!(flake.opacity <= to_side / FADE, "{flake:?} is cut off");
        }
    }
}

const FRAME: f32 = 1.0 / 30.0;

/// The flakes behind a card, frame by frame from `from` on.
fn follow(shown: &mut Shown, card_bottom: f32, from: i32, frames: i32) -> Vec<Vec<Flake>> {
    (from..from + frames)
        .map(|frame| {
            let seconds = frame as f32 * FRAME;
            let mut flakes = flakes(Layer::Back, seconds, Noise::new(NOISE_SEED), window());
            shown.follow(&mut flakes, px(card_bottom), seconds);
            flakes
        })
        .collect()
}

fn seen_below(flakes: &[Flake], y: f32) -> usize {
    flakes
        .iter()
        .filter(|flake| flake.y > y && flake.can_be_seen())
        .count()
}

#[test]
fn flakes_fade_as_they_fall_towards_the_edge_below_the_card() {
    let edge = 260.0 + BELOW_CARD;
    for flakes in follow(&mut Shown::default(), 260.0, 0, 900) {
        for flake in flakes.iter().filter(|flake| flake.can_be_seen()) {
            let above_edge = edge - flake.y;
            assert!(flake.opacity <= above_edge / FADE + 0.01, "{flake:?}");
        }
    }
}

#[test]
fn flakes_below_a_card_that_shrank_fade_where_they_are() {
    let mut shown = Shown::default();
    let before = follow(&mut shown, 600.0, 0, 30);
    let edge = 260.0 + BELOW_CARD;
    let seen = seen_below(&before[29], edge);
    assert!(seen > 10);
    let after = follow(&mut shown, 260.0, 30, 120);
    // The first frame still has them all, and none pops out later.
    assert!(seen_below(&after[0], edge) >= seen - 1);
    let mut last = &before[29];
    for now in &after {
        for (was, is) in last.iter().zip(now) {
            assert!(was.opacity - is.opacity < 0.1, "{was:?} {is:?}");
        }
        last = now;
    }
    // The slowest needs a little over three seconds.
    assert_eq!(seen_below(&after[100], edge), 0);
}

#[test]
fn flakes_come_softly_below_a_card_that_grew() {
    let mut shown = Shown::default();
    follow(&mut shown, 260.0, 0, 30);
    let after = follow(&mut shown, 600.0, 30, 120);
    let edge = 260.0 + BELOW_CARD;
    for flake in after[0].iter().filter(|flake| flake.y > edge) {
        assert!(flake.opacity < 0.1, "{flake:?} pops in");
    }
    assert!(seen_below(&after[100], edge) > 10);
}

#[test]
fn flakes_fade_by_the_time_that_passed_and_not_by_the_frames() {
    let edge = 260.0 + BELOW_CARD;
    // Two snowfalls below a card that then shrinks, one followed in six
    // frames and the other in one.
    let (mut often, mut once) = (Shown::default(), Shown::default());
    let start = follow(&mut often, 600.0, 0, 1).remove(0);
    follow(&mut once, 600.0, 0, 1);

    let often = follow(&mut often, 260.0, 1, 6).remove(5);
    let once = follow(&mut once, 260.0, 6, 1).remove(0);

    let mut compared = 0;
    for ((was, often), once) in start.iter().zip(&often).zip(&once) {
        // Below the edge all the time, so on the way out in every frame.
        if was.y > edge && often.y > edge && was.can_be_seen() {
            assert!(
                (often.opacity - once.opacity).abs() < 0.01,
                "{often:?} and {once:?}"
            );
            compared += 1;
        }
    }
    assert!(compared > 10);
}

#[test]
fn flakes_in_front_never_reach_the_card() {
    for seconds in moments() {
        assert!(all(FRONT, seconds).iter().all(|flake| flake.y < 166.0));
    }
}

#[test]
fn every_flake_is_in_one_layer() {
    let count = |layer| flakes(layer, 1.0, Noise::new(NOISE_SEED), window()).len();
    assert_eq!(count(Layer::Back) + count(FRONT), FLAKES as usize);
    assert_eq!(count(FRONT), (FLAKES / FRONT_EVERY) as usize);
}

#[test]
fn a_flake_falls_steadily_and_without_a_jump_while_it_is_seen() {
    for index in 0..FLAKES {
        let at = |t: f32| flake(index, t, Noise::new(NOISE_SEED), window());
        for frame in 0..900 {
            let (now, next) = (at(frame as f32 * FRAME), at((frame + 1) as f32 * FRAME));
            if now.opacity > 0.0 && next.opacity > 0.0 {
                assert!(next.y > now.y && next.y - now.y < 1.6, "{now:?} {next:?}");
                assert!((next.x - now.x).abs() < 1.6, "{now:?} {next:?}");
            }
        }
    }
}

#[test]
fn another_seed_is_another_snowfall() {
    let first = flake(1, 0.0, Noise::new(1), window());
    assert_ne!(first, flake(1, 0.0, Noise::new(2), window()));
}
