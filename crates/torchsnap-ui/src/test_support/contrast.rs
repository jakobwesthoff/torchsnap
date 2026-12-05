// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! WCAG 2.x contrast ratios of the theme's colours, for the tests that pin
//! them.

use gpui::{Hsla, Rgba};

/// WCAG relative luminance of an opaque colour.
pub fn luminance(colour: Rgba) -> f32 {
    let linear = |c: f32| {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}

/// `top` painted over the opaque `under`.
pub fn over(top: Hsla, under: Rgba) -> Rgba {
    let top = Rgba::from(top);
    let mix = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
    let mut over = under;
    over.r = mix(top.r, under.r);
    over.g = mix(top.g, under.g);
    over.b = mix(top.b, under.b);
    over
}

/// The contrast ratio of two opaque colours, from 1 to 21.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (light, dark) = (
        luminance(a).max(luminance(b)),
        luminance(a).min(luminance(b)),
    );
    (light + 0.05) / (dark + 0.05)
}

#[cfg(test)]
#[path = "contrast_tests.rs"]
mod tests;
