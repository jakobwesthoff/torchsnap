// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn text_sizes(metrics: &Metrics) -> [TextSize; 9] {
    [
        metrics.text_micro,
        metrics.text_caption,
        metrics.text_xs,
        metrics.text_control,
        metrics.text_sm,
        metrics.text_base,
        metrics.text_lg,
        metrics.text_title,
        metrics.text_display,
    ]
}

#[test]
fn text_sizes_grow_and_each_line_fits_its_text() {
    let sizes = text_sizes(&Metrics::standard());
    for pair in sizes.windows(2) {
        assert!(pair[0].size < pair[1].size);
        assert!(pair[0].line_height <= pair[1].line_height);
    }
    for size in sizes {
        assert!(size.line_height > size.size);
    }
}

#[test]
fn line_heights_are_whole_pixels() {
    // A fractional line height lets rows drift apart by sub-pixel
    // rounding.
    for size in text_sizes(&Metrics::standard()) {
        assert_eq!(f32::from(size.line_height).fract(), 0.0);
    }
}

#[test]
fn display_text_is_28_on_a_36_point_line() {
    let display = Metrics::standard().text_display;
    assert_eq!(display.size, px(28.0));
    assert_eq!(display.line_height, px(36.0));
}

#[test]
fn radii_and_control_heights_grow() {
    let m = Metrics::standard();
    assert!(m.radius_sm < m.radius_md);
    assert!(m.radius_md < m.radius_lg);
    assert!(m.radius_lg < m.radius_xl);
    assert!(m.control_sm < m.control_md);
    assert!(m.control_md < m.control_lg);
}

#[test]
fn a_default_button_is_text_xs_with_padding_1_5() {
    let m = Metrics::standard();
    assert_eq!(
        m.control_md,
        m.text_xs.line_height + Metrics::space(1.5) * 2.0
    );
}

#[test]
fn spacing_steps_are_four_pixels() {
    assert_eq!(Metrics::space(0.0), px(0.0));
    assert_eq!(Metrics::space(1.0), px(4.0));
    assert_eq!(Metrics::space(1.5), px(6.0));
    assert_eq!(Metrics::space(6.0), px(24.0));
}
