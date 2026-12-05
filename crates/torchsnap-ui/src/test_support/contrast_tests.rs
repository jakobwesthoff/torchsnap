// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn black_on_white_is_21_and_a_colour_on_itself_is_1() {
    let white = gpui::Rgba::from(gpui::white());
    let black = gpui::Rgba::from(gpui::black());
    assert!((contrast(black, white) - 21.0).abs() < 0.01);
    assert!((contrast(white, white) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn a_half_transparent_white_over_black_is_mid_grey() {
    let black = gpui::Rgba::from(gpui::black());
    let mixed = over(gpui::white().opacity(0.5), black);
    assert!((mixed.r - 0.5).abs() < 0.01 && (mixed.g - 0.5).abs() < 0.01);
}
