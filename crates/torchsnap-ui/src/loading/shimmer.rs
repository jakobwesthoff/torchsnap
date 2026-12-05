// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The highlight band that sweeps across a loading box.
//!
//! GPUI's gradients have two stops, so the band is two quads side by side,
//! one fading in and one fading out, inside a box that clips them.

use std::time::Duration;

use gpui::{Div, Hsla, ParentElement, Styled, div, linear_color_stop, linear_gradient, relative};

/// How long one sweep takes, from the band entering on the left to it
/// leaving on the right.
pub const PERIOD: Duration = Duration::from_millis(1400);

/// How strongly the band's middle shows against the box it crosses.
pub const HIGHLIGHT_OPACITY: f32 = 0.10;

/// The band's width as a share of the box's width.
const BAND_WIDTH: f32 = 0.4;

/// How far along the sweep a wait of `waited` is, from 0 to 1.
pub fn phase(waited: Duration) -> f32 {
    (waited.as_secs_f32() % PERIOD.as_secs_f32()) / PERIOD.as_secs_f32()
}

/// The band's left edge at `phase`, as a share of the box's width. The
/// band starts fully left of the box and ends fully right of it.
pub fn left_edge(phase: f32) -> f32 {
    -BAND_WIDTH + (1.0 + BAND_WIDTH) * phase
}

/// The band at `phase`, to be placed in a relatively positioned box that
/// clips its children. `highlight` is the colour at the band's middle.
pub fn band(phase: f32, highlight: Hsla) -> Div {
    let clear = highlight.opacity(0.0);
    let half = |from: Hsla, to: Hsla| {
        div().h_full().w(relative(0.5)).bg(linear_gradient(
            90.,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        ))
    };
    div()
        .absolute()
        .top_0()
        .h_full()
        .left(relative(left_edge(phase)))
        .w(relative(BAND_WIDTH))
        .flex()
        .child(half(clear, highlight))
        .child(half(highlight, clear))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phase_runs_from_zero_to_one_and_wraps() {
        assert_eq!(phase(Duration::ZERO), 0.0);
        assert!((phase(PERIOD / 2) - 0.5).abs() < 1e-4);
        assert!(phase(PERIOD * 3 + PERIOD / 4) - 0.25 < 1e-3);
        assert!(phase(PERIOD - Duration::from_millis(1)) < 1.0);
    }

    #[test]
    fn the_band_enters_left_of_the_box_and_leaves_right_of_it() {
        assert_eq!(left_edge(0.0), -BAND_WIDTH);
        assert!((left_edge(1.0) - 1.0).abs() < 1e-6);
        assert!(left_edge(0.5) > left_edge(0.25));
    }
}
