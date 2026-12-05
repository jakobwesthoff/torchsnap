// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_phase_runs_from_zero_to_one_and_wraps() {
    assert_eq!(phase(Duration::ZERO), 0.0);
    assert!((phase(PERIOD / 2) - 0.5).abs() < 1e-4);
    assert!(phase(PERIOD * 3 + PERIOD / 4) - 0.25 < 1e-3);
    assert!(phase(PERIOD - Duration::from_millis(1)) < 1.0);
}

#[test]
fn the_sweep_scales_with_the_surface() {
    assert_eq!(sweep(0.0, 200.0), (-80.0, 80.0));
    let (left, width) = sweep(1.0, 200.0);
    assert!((left - 200.0).abs() < 1e-3 && width == 80.0);
}

#[test]
fn the_band_enters_left_of_the_box_and_leaves_right_of_it() {
    assert_eq!(left_edge(0.0), -BAND_WIDTH);
    assert!((left_edge(1.0) - 1.0).abs() < 1e-6);
    assert!(left_edge(0.5) > left_edge(0.25));
}
