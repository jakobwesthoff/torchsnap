// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::windows::launcher::snow::figure::Stand;

const WIDTH: f32 = 680.0;

fn figure() -> Figure {
    Figure {
        stand: Stand {
            left: 244.0,
            top: -182.0,
            size: 192.0,
            ground: 10.0,
        },
        scale: 1.0,
        feet: (300.0, 380.0),
        surfaces: vec![(0..100).map(|x| (290.0 + x as f32, -150.0)).collect()],
    }
}

fn snow(growth: f32, figure: Option<&Figure>) -> CardSnow<'_> {
    CardSnow {
        card: Card {
            width: WIDTH,
            corner_radius: 16.0,
        },
        growth,
        noise: Noise::new(7),
        figure,
        parted: false,
    }
}

fn columns() -> impl Iterator<Item = f32> {
    (0..=680).map(|x| x as f32)
}

#[test]
fn the_snow_lies_on_the_card_and_hangs_a_little_over_it() {
    let snow = snow(1.0, None);
    for x in columns().filter(|x| (20.0..660.0).contains(x)) {
        let Edges { upper, lower } = snow.at(x);
        assert!((-33.0..-8.0).contains(&upper), "{upper} at {x}");
        assert!((0.5..8.0).contains(&lower), "{lower} at {x}");
    }
}

#[test]
fn it_ends_on_the_cards_round_corners() {
    let snow = snow(1.0, None);
    for x in [0.0, WIDTH] {
        assert_eq!(
            snow.at(x),
            Edges {
                upper: 16.0,
                lower: 16.0
            }
        );
    }
}

#[test]
fn a_card_with_other_corners_moves_the_ends_of_the_snow() {
    let mut snow = snow(1.0, None);
    snow.card.corner_radius = 4.0;
    assert_eq!(snow.at(0.0).upper, 4.0);
    snow.card.width = 500.0;
    assert_eq!(snow.at(500.0).lower, 4.0);
}

#[test]
fn more_growth_is_higher_everywhere_and_keeps_the_form() {
    let (some, more) = (snow(0.4, None), snow(0.8, None));
    for x in columns().filter(|x| (24.0..656.0).contains(x)) {
        let (some, more) = (some.at(x).upper, more.at(x).upper);
        assert!((more / some - 2.0).abs() < 0.001, "{some} {more} at {x}");
    }
}

#[test]
fn the_snow_reaches_below_the_feet_and_not_below_the_rest() {
    let figure = figure();
    let (with, without) = (snow(1.0, Some(&figure)), snow(1.0, None));
    assert!(with.at(340.0).lower > figure.stand.ground);
    for x in [100.0, 224.0, 456.0, 600.0] {
        assert_eq!(with.at(x), without.at(x));
    }
}

#[test]
fn parted_snow_has_a_gap_in_the_middle_and_is_the_same_further_out() {
    let figure = figure();
    let whole = snow(1.0, Some(&figure));
    let parted = CardSnow {
        parted: true,
        ..snow(1.0, Some(&figure))
    };
    let Edges { upper, lower } = parted.at(WIDTH / 2.0);
    assert_eq!(upper, lower);
    assert_eq!(parted.at(200.0), whole.at(200.0));
}

#[test]
fn the_snow_in_front_ends_where_the_cards_snow_ends() {
    let figure = figure();
    let card = snow(1.0, Some(&figure));
    let feet = FeetSnow {
        snow: &card,
        figure: &figure,
    };
    for x in columns().filter(|x| *x < WIDTH) {
        let (front, behind) = (feet.at(x), card.at(x));
        assert_eq!(front.lower, behind.lower);
        assert!(front.upper >= behind.upper.min(front.lower), "at {x}");
    }
    assert!(feet.at(340.0).upper < figure.stand.ground);
    assert_eq!(feet.at(-3.0), Edges::NONE);
    assert_eq!(feet.at(WIDTH), Edges::NONE);
}

#[test]
fn a_cap_lies_on_its_surface_and_ends_with_it() {
    let figure = figure();
    let cap = Cap::new(&figure, 0, 1.0, Noise::new(7), -182.0);
    let Edges { upper, lower } = cap.at(340.0);
    assert!(upper < -155.0 && lower > -150.0, "{upper} {lower}");
    assert_eq!(cap.at(289.0), Edges::NONE);
    assert_eq!(cap.at(390.0), Edges::NONE);
    let end = cap.at(389.0);
    assert_eq!(end.upper, end.lower);
}

#[test]
fn a_cap_under_the_window_edge_stays_below_it() {
    let figure = figure();
    let ceiling = -156.0;
    let cap = Cap::new(&figure, 0, 1.0, Noise::new(7), ceiling);
    for x in 290..390 {
        assert!(cap.at(x as f32).upper >= ceiling, "at {x}");
    }
}
