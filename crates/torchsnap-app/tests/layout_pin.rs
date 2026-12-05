// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model crate sizes an inline view with its own table of line
//! heights, because the ui crate may not depend on the model and the model
//! may not depend on the ui crate. This test keeps the table equal to the
//! theme's metrics, which the launcher draws with.

use torchsnap_gadget_ui::ui::layout::HOST;
use torchsnap_ui::theme::Metrics;

fn points(pixels: gpui::Pixels) -> f32 {
    f32::from(pixels)
}

#[test]
fn the_models_line_heights_are_the_themes() {
    let metrics = Metrics::standard();
    let pairs = [
        (
            "display",
            HOST.text_display,
            metrics.text_display.line_height,
        ),
        ("title", HOST.text_title, metrics.text_base.line_height),
        ("body", HOST.text_body, metrics.text_sm.line_height),
        ("mono", HOST.text_mono, metrics.text_sm.line_height),
        ("caption", HOST.text_caption, metrics.text_xs.line_height),
    ];
    for (name, model, theme) in pairs {
        assert_eq!(model, points(theme), "{name} line height");
    }
}

#[test]
fn the_display_text_is_28_points_on_a_36_point_line() {
    let display = Metrics::standard().text_display;
    assert_eq!(points(display.size), 28.0);
    assert_eq!(HOST.text_display, 36.0);
}

#[test]
fn the_badge_is_as_tall_as_the_model_says() {
    assert_eq!(HOST.badge, torchsnap_ui::controls::badge::Badge::HEIGHT);
}
