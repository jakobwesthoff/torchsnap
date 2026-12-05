// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the `Slider`. The sample texts are demo content, not
//! strings of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use torchsnap_ui::controls::slider::Slider;
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("Slider", "default", default),
    Story::new("Slider", "unit", unit),
    Story::new("Slider", "fixed-label", fixed_label),
    Story::new("Slider", "at-minimum", at_minimum),
    Story::new("Slider", "at-maximum", at_maximum),
    Story::new("Slider", "disabled", disabled),
];

/// A slider in the width a settings row gives it.
fn row(slider: Slider) -> AnyElement {
    div().w(px(320.)).child(slider).into_any_element()
}

fn default(_: &mut Window, _: &mut App) -> AnyElement {
    row(Slider::new(
        "story-slider-default",
        40.0,
        0.0,
        100.0,
        "Volume",
    ))
}

fn unit(_: &mut Window, _: &mut App) -> AnyElement {
    row(
        Slider::new("story-slider-unit", 30.0, 1.0, 365.0, "Keep history")
            .format(|days| format!("{days} {}", if days == 1.0 { "day" } else { "days" })),
    )
}

fn fixed_label(_: &mut Window, _: &mut App) -> AnyElement {
    row(Slider::new(
        "story-slider-fixed-label",
        365.0,
        1.0,
        365.0,
        "Keep history",
    )
    .format(|days| match days {
        365.0 => "1 year".to_string(),
        days => format!("{days} days"),
    }))
}

fn at_minimum(_: &mut Window, _: &mut App) -> AnyElement {
    row(Slider::new("story-slider-min", 0.0, 0.0, 10.0, "Level"))
}

fn at_maximum(_: &mut Window, _: &mut App) -> AnyElement {
    row(Slider::new("story-slider-max", 10.0, 0.0, 10.0, "Level"))
}

fn disabled(_: &mut Window, _: &mut App) -> AnyElement {
    row(Slider::new("story-slider-disabled", 60.0, 0.0, 100.0, "Volume").disabled(true))
}
