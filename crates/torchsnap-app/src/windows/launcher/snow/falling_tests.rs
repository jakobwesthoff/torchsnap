// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const NOISE_SEED: u32 = 3;

fn window() -> Size<Pixels> {
    size(px(808.0), px(796.0))
}

fn all(layer: Layer, seconds: f32) -> Vec<Flake> {
    (0..FLAKES)
        .filter_map(|index| flake_in(layer, index, seconds, Noise::new(NOISE_SEED), window()))
        .collect()
}

/// Below the window, so that only the window's sides matter.
const BACK: Layer = Layer::Back {
    lower_edge: px(900.0),
};

const FRONT: Layer = Layer::Front {
    card_top: px(180.0),
};

fn moments() -> impl Iterator<Item = f32> {
    (0..400).map(|n| n as f32 * 1.7)
}

#[test]
fn flakes_fade_towards_every_side_of_the_window() {
    for seconds in moments() {
        for flake in all(BACK, seconds) {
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

#[test]
fn flakes_fade_towards_the_lower_edge() {
    let layer = Layer::Back {
        lower_edge: px(400.0),
    };
    for seconds in moments() {
        for flake in all(layer, seconds) {
            let above_edge = 400.0 - flake.y;
            assert!(above_edge > 0.0, "{flake:?} is below the edge");
            assert!(flake.opacity <= above_edge / FADE, "{flake:?} is cut off");
        }
    }
}

#[test]
fn flakes_in_front_never_reach_the_card() {
    for seconds in moments() {
        assert!(all(FRONT, seconds).iter().all(|flake| flake.y < 166.0));
    }
}

#[test]
fn every_flake_is_in_one_layer() {
    let behind =
        |index: i32| moments().any(|t| flake_in(BACK, index, t, Noise::new(3), window()).is_some());
    let in_front = |index: i32| {
        moments().any(|t| flake_in(FRONT, index, t, Noise::new(3), window()).is_some())
    };
    for index in 0..FLAKES {
        assert!(behind(index) != in_front(index), "flake {index}");
    }
}

#[test]
fn a_flake_falls_steadily_and_without_a_jump_while_it_is_seen() {
    let step = 1.0 / 30.0;
    for index in 0..FLAKES {
        let at = |t: f32| flake(index, t, Noise::new(NOISE_SEED), window());
        for frame in 0..900 {
            let (now, next) = (at(frame as f32 * step), at((frame + 1) as f32 * step));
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
