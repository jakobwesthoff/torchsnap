// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn text_sizes(metrics: &Metrics) -> [TextMetrics; 9] {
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

/// A regular button sets its label in `base` and a small one in `sm`, the
/// 14 on 20 and 12 on 16 points the buttons had before they named a step.
#[test]
fn the_button_text_steps_are_14_on_20_and_12_on_16() {
    let m = Metrics::standard();
    assert_eq!(
        (m.text_base.size, m.text_base.line_height),
        (px(14.0), px(20.0))
    );
    assert_eq!(
        (m.text_sm.size, m.text_sm.line_height),
        (px(12.0), px(16.0))
    );
}

#[test]
fn radii_and_control_heights_grow() {
    let m = Metrics::standard();
    assert!(m.radius_sm < m.radius_md);
    assert!(m.radius_md < m.radius_lg);
    assert!(m.radius_lg < m.radius_xl);
    assert!(m.radius_xl < m.radius_2xl);
    assert!(m.control_sm < m.control_md);
    assert!(m.control_md < m.control_lg);
}

#[test]
fn the_radii_are_4_6_8_12_and_16_points() {
    let m = Metrics::standard();
    let radii = [
        m.radius_sm,
        m.radius_md,
        m.radius_lg,
        m.radius_xl,
        m.radius_2xl,
    ];
    assert_eq!(radii, [px(4.0), px(6.0), px(8.0), px(12.0), px(16.0)]);
}

#[test]
fn every_wire_radius_has_its_metrics_step() {
    use torchsnap_ui_kit::tokens::Radius;

    let m = Metrics::standard();
    assert_eq!(m.radius(Radius::Sm), Some(m.radius_sm));
    assert_eq!(m.radius(Radius::Md), Some(m.radius_md));
    assert_eq!(m.radius(Radius::Lg), Some(m.radius_lg));
    assert_eq!(m.radius(Radius::Xl), Some(m.radius_xl));
    assert_eq!(m.radius(Radius::TwoXl), Some(m.radius_2xl));
    assert_eq!(m.radius(Radius::Full), None, "full follows the box");
}

#[test]
fn the_control_heights_are_24_28_and_32_points() {
    let m = Metrics::standard();
    assert_eq!(
        [m.control_sm, m.control_md, m.control_lg],
        [px(24.0), px(28.0), px(32.0)]
    );
}

#[test]
fn a_regular_button_is_control_lg_high_and_a_small_one_control_sm() {
    use torchsnap_ui_kit::components::ButtonSize;

    let m = Metrics::standard();
    assert_eq!(
        crate::controls::Button::height(ButtonSize::Regular, &m),
        m.control_lg
    );
    assert_eq!(
        crate::controls::Button::height(ButtonSize::Small, &m),
        m.control_sm
    );
}

#[test]
fn the_icon_steps_are_12_16_20_28_and_36_points() {
    let m = Metrics::standard();
    assert_eq!(
        [m.icon_xs, m.icon_sm, m.icon_md, m.icon_lg, m.icon_xl],
        [px(12.0), px(16.0), px(20.0), px(28.0), px(36.0)]
    );
}

/// The wire's four sizes are four of the host's five steps, so a gadget's
/// icon and the host's own icon of the same name have one side.
#[test]
fn every_wire_icon_size_is_a_step() {
    use torchsnap_ui_kit::tokens::IconSize;

    let m = Metrics::standard();
    assert_eq!(m.icon(IconSize::Sm), m.icon_step(IconStep::Sm));
    assert_eq!(m.icon(IconSize::Md), m.icon_step(IconStep::Md));
    assert_eq!(m.icon(IconSize::Lg), m.icon_step(IconStep::Lg));
    assert_eq!(m.icon(IconSize::Xl), m.icon_step(IconStep::Xl));
    assert_eq!(m.icon_step(IconStep::Xs), m.icon_xs);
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

/// Each height the kit states in points for a gadget's tree is the host's
/// own metric: the kit may not depend on `Metrics`, so this test is what
/// keeps the two from drifting apart.
#[test]
fn the_kits_heights_are_the_metrics() {
    use torchsnap_ui_kit::components::{
        BADGE_HEIGHT, BUTTON_HEIGHT, CODE_LINE_HEIGHT, SMALL_BUTTON_HEIGHT,
    };

    let metrics = Metrics::standard();
    assert_eq!(px(BUTTON_HEIGHT), metrics.control_lg);
    assert_eq!(px(SMALL_BUTTON_HEIGHT), metrics.control_sm);
    assert_eq!(px(BADGE_HEIGHT), metrics.badge_height);
    assert_eq!(px(CODE_LINE_HEIGHT), metrics.code_line_height);
}

#[test]
fn an_overlay_keeps_two_spacing_steps_from_the_window() {
    assert_eq!(Metrics::standard().window_margin, Metrics::space(2.0));
}

/// A line of a long text or of code sits in a row of the kit's
/// `CODE_LINE_HEIGHT`: `text_base` for the normal font, `text_sm` for the
/// monospaced one. A taller line height would cut the line in its row.
#[test]
fn the_lines_of_a_long_text_fit_their_row() {
    use torchsnap_ui_kit::tokens::TextSize;

    let metrics = Metrics::standard();
    let row = metrics.code_line_height;
    assert!(metrics.text_base.line_height <= row);
    assert!(metrics.text_sm.line_height <= row);
    assert_eq!(metrics.text(TextSize::Base), metrics.text_base);
    assert_eq!(metrics.text(TextSize::Sm), metrics.text_sm);
}
