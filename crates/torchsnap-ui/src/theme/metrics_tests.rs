// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn text_sizes(metrics: &Metrics) -> [TextSize; 9] {
    [
        metrics.text_2xs,
        metrics.text_xs,
        metrics.text_sm,
        metrics.text_md,
        metrics.text_base,
        metrics.text_lg,
        metrics.text_xl,
        metrics.text_2xl,
        metrics.text_3xl,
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
fn the_3xl_step_is_28_on_a_36_point_line() {
    let display = Metrics::standard().text_3xl;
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
fn a_default_button_is_the_sm_step_with_padding_1_5() {
    let m = Metrics::standard();
    assert_eq!(
        m.control_md,
        m.text_sm.line_height + Metrics::space(1.5) * 2.0
    );
}

#[test]
fn spacing_steps_are_four_pixels() {
    assert_eq!(Metrics::space(0.0), px(0.0));
    assert_eq!(Metrics::space(1.0), px(4.0));
    assert_eq!(Metrics::space(1.5), px(6.0));
    assert_eq!(Metrics::space(6.0), px(24.0));
}

/// A line of a long text or of code sits in a row of the kit's
/// `CODE_LINE_HEIGHT`: `text_base` for the normal font, `text_sm` for the
/// monospaced one. A taller line height would cut the line in its row.
#[test]
fn the_lines_of_a_long_text_fit_their_row() {
    use crate::primitive::style::text_step;
    use torchsnap_ui_kit::components::CODE_LINE_HEIGHT;
    use torchsnap_ui_kit::tokens::TextSize as Step;

    let metrics = Metrics::standard();
    let row = px(CODE_LINE_HEIGHT);
    assert!(metrics.text_base.line_height <= row);
    assert!(metrics.text_sm.line_height <= row);
    assert_eq!(text_step(Step::Base).of(&metrics), metrics.text_base);
    assert_eq!(text_step(Step::Sm).of(&metrics), metrics.text_sm);
}
