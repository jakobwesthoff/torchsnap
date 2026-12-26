// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const NOISE: Noise = Noise { seed: 7 };

fn points() -> impl Iterator<Item = (f32, f32)> {
    (0..4000).map(|n| (n as f32 * 0.37 - 500.0, n as f32 * 0.11 - 90.0))
}

#[test]
fn the_noise_stays_from_0_to_1_and_uses_the_range() {
    let values: Vec<f32> = points().map(|(x, y)| NOISE.at(x, y)).collect();
    let low = values.iter().copied().fold(f32::MAX, f32::min);
    let high = values.iter().copied().fold(f32::MIN, f32::max);
    assert!((0.0..0.25).contains(&low), "{low}");
    assert!((0.75..=1.0).contains(&high), "{high}");
}

#[test]
fn every_corner_of_the_grid_is_the_middle() {
    for corner in -20..20 {
        assert_eq!(NOISE.at(corner as f32, (corner * 3) as f32), 0.5);
    }
}

#[test]
fn neighbouring_points_have_close_values_also_across_a_grid_line() {
    for (x, y) in points() {
        let step = (NOISE.at(x + 0.01, y) - NOISE.at(x, y)).abs();
        assert!(step < 0.03, "{step} at {x}, {y}");
    }
    assert!((NOISE.at(2.9999, 0.4) - NOISE.at(3.0001, 0.4)).abs() < 0.001);
}

#[test]
fn a_seed_repeats_its_numbers_and_another_seed_has_others() {
    let same = Noise::new(7);
    let other = Noise::new(8);
    assert_eq!(NOISE.wave(123.4), same.wave(123.4));
    assert_eq!(NOISE.random(5), same.random(5));
    assert_ne!(NOISE.wave(123.4), other.wave(123.4));
    assert_ne!(NOISE.random(5), other.random(5));
}

#[test]
fn random_numbers_spread_evenly() {
    let mut tenths = [0; 10];
    for index in -5000..5000 {
        let value = NOISE.random(index);
        assert!((0.0..=1.0).contains(&value), "{value}");
        tenths[((value * 10.0) as usize).min(9)] += 1;
    }
    assert!(
        tenths.iter().all(|count| (850..1150).contains(count)),
        "{tenths:?}"
    );
}
