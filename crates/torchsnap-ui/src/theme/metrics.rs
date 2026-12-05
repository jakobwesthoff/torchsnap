// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Radii, spacing, control heights and font sizes with fixed line
//! heights.
//!
//! The values are Tailwind's steps, which the React UI uses. Every text
//! size comes with its line height, because the test platform's fake text
//! system measures text differently from the real one: components take
//! heights from here, never from measured text.

use gpui::{Pixels, px};

/// A font size and the line height that goes with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSize {
    pub size: Pixels,
    pub line_height: Pixels,
}

const fn text(size: f32, line_height: f32) -> TextSize {
    TextSize {
        size: px(size),
        line_height: px(line_height),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    // Corner radii: Tailwind's `rounded`, `rounded-md`, `rounded-lg`
    // and `rounded-xl`.
    pub radius_sm: Pixels,
    pub radius_md: Pixels,
    pub radius_lg: Pixels,
    pub radius_xl: Pixels,

    // Heights of controls that sit in a row: Tailwind's `h-6`, `h-7`
    // and `h-8`. `control_md` is the height of the React buttons
    // (`py-1.5` around 16 px of `text-xs`).
    pub control_sm: Pixels,
    pub control_md: Pixels,
    pub control_lg: Pixels,

    // The text sizes of the React UI. `micro` and `caption` are its
    // `text-[10px]` and `text-[11px]` badges and notes.
    pub text_micro: TextSize,
    pub text_caption: TextSize,
    pub text_xs: TextSize,
    /// The 13 px text of controls and form fields, between `xs` and `sm`.
    pub text_control: TextSize,
    pub text_sm: TextSize,
    pub text_base: TextSize,
    pub text_lg: TextSize,
    /// The title of a page or a welcome screen.
    pub text_title: TextSize,
    /// The large figure of an inline view, such as a calculator's answer.
    pub text_display: TextSize,
}

impl Metrics {
    /// One step of the spacing scale is four pixels, like Tailwind's:
    /// `space(1.5)` is `gap-1.5`.
    pub fn space(steps: f32) -> Pixels {
        px(steps * 4.0)
    }

    pub const fn standard() -> Self {
        Self {
            radius_sm: px(4.0),
            radius_md: px(6.0),
            radius_lg: px(8.0),
            radius_xl: px(12.0),

            control_sm: px(24.0),
            control_md: px(28.0),
            control_lg: px(32.0),

            text_micro: text(10.0, 14.0),
            text_caption: text(11.0, 16.0),
            text_xs: text(12.0, 16.0),
            text_control: text(13.0, 16.0),
            text_sm: text(14.0, 20.0),
            text_base: text(16.0, 24.0),
            text_lg: text(18.0, 28.0),
            text_title: text(20.0, 28.0),
            text_display: text(28.0, 36.0),
        }
    }
}

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
