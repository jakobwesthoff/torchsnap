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
use torchsnap_ui_kit::tokens::{IconSize, Radius, TextSize};

/// A font size and the line height that goes with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    pub size: Pixels,
    pub line_height: Pixels,
}

const fn text(size: f32, line_height: f32) -> TextMetrics {
    TextMetrics {
        size: px(size),
        line_height: px(line_height),
    }
}

/// The sizes of the host's own icons: the wire's four and `Xs`, which only
/// the host uses, for the console's detail icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconStep {
    /// 12 px.
    Xs,
    /// 16 px.
    Sm,
    /// 20 px.
    #[default]
    Md,
    /// 28 px.
    Lg,
    /// 36 px.
    Xl,
}

impl From<IconSize> for IconStep {
    fn from(size: IconSize) -> Self {
        match size {
            IconSize::Sm => Self::Sm,
            IconSize::Md => Self::Md,
            IconSize::Lg => Self::Lg,
            IconSize::Xl => Self::Xl,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    // Corner radii: Tailwind's `rounded`, `rounded-md`, `rounded-lg`
    // and `rounded-xl`, and a 16 point step for the launcher's card.
    pub radius_sm: Pixels,
    pub radius_md: Pixels,
    pub radius_lg: Pixels,
    pub radius_xl: Pixels,
    pub radius_2xl: Pixels,

    // The sides of an icon's box: `IconStep`. Gadget UI's `IconSize` names
    // the same steps but `xs`.
    pub icon_xs: Pixels,
    pub icon_sm: Pixels,
    pub icon_md: Pixels,
    pub icon_lg: Pixels,
    pub icon_xl: Pixels,

    // Heights of controls that sit in a row: Tailwind's `h-6`, `h-7`
    // and `h-8`. `control_md` is the height of the React buttons
    // (`py-1.5` around 16 px of `text-xs`).
    pub control_sm: Pixels,
    pub control_md: Pixels,
    pub control_lg: Pixels,
    /// The height of a badge.
    pub badge_height: Pixels,
    /// The row of one line of code or of a long text, taller than the line
    /// of `text_base` so that line fits it.
    pub code_line_height: Pixels,
    /// The room an overlay keeps from the window's edge.
    pub window_margin: Pixels,

    // The nine text steps, `2xs` (10 px) to `3xl` (28 px), with `base` at
    // 14 px. Gadget UI's text sizes name the same steps.
    pub text_2xs: TextMetrics,
    pub text_xs: TextMetrics,
    pub text_sm: TextMetrics,
    /// The 13 px text of controls and form fields.
    pub text_md: TextMetrics,
    pub text_base: TextMetrics,
    pub text_lg: TextMetrics,
    pub text_xl: TextMetrics,
    /// The title of a page or a welcome screen.
    pub text_2xl: TextMetrics,
    /// The large figure of an inline view, such as a calculator's answer.
    pub text_3xl: TextMetrics,
}

impl Metrics {
    /// One step of the spacing scale is four pixels, like Tailwind's:
    /// `space(1.5)` is `gap-1.5`.
    pub fn space(steps: f32) -> Pixels {
        px(steps * 4.0)
    }

    /// The corner radius of `radius`, `None` for `full`, which is half the
    /// shorter side of the box and so has no fixed size.
    pub fn radius(&self, radius: Radius) -> Option<Pixels> {
        match radius {
            Radius::Sm => Some(self.radius_sm),
            Radius::Md => Some(self.radius_md),
            Radius::Lg => Some(self.radius_lg),
            Radius::Xl => Some(self.radius_xl),
            Radius::TwoXl => Some(self.radius_2xl),
            Radius::Full => None,
        }
    }

    /// The side of the box of an icon of `step`.
    pub fn icon_step(&self, step: IconStep) -> Pixels {
        match step {
            IconStep::Xs => self.icon_xs,
            IconStep::Sm => self.icon_sm,
            IconStep::Md => self.icon_md,
            IconStep::Lg => self.icon_lg,
            IconStep::Xl => self.icon_xl,
        }
    }

    /// The side of the box of an icon of the wire's `size`.
    pub fn icon(&self, size: IconSize) -> Pixels {
        self.icon_step(size.into())
    }

    /// The size and line height of `size`.
    pub fn text(&self, size: TextSize) -> TextMetrics {
        match size {
            TextSize::TwoXs => self.text_2xs,
            TextSize::Xs => self.text_xs,
            TextSize::Sm => self.text_sm,
            TextSize::Md => self.text_md,
            TextSize::Base => self.text_base,
            TextSize::Lg => self.text_lg,
            TextSize::Xl => self.text_xl,
            TextSize::TwoXl => self.text_2xl,
            TextSize::ThreeXl => self.text_3xl,
        }
    }

    pub const fn standard() -> Self {
        Self {
            radius_sm: px(4.0),
            radius_md: px(6.0),
            radius_lg: px(8.0),
            radius_xl: px(12.0),
            radius_2xl: px(16.0),

            icon_xs: px(12.0),
            icon_sm: px(16.0),
            icon_md: px(20.0),
            icon_lg: px(28.0),
            icon_xl: px(36.0),

            control_sm: px(24.0),
            control_md: px(28.0),
            control_lg: px(32.0),
            badge_height: px(20.0),
            code_line_height: px(20.0),
            window_margin: px(8.0),

            text_2xs: text(10.0, 14.0),
            text_xs: text(11.0, 16.0),
            text_sm: text(12.0, 16.0),
            text_md: text(13.0, 16.0),
            text_base: text(14.0, 20.0),
            text_lg: text(16.0, 24.0),
            text_xl: text(18.0, 28.0),
            text_2xl: text(20.0, 28.0),
            text_3xl: text(28.0, 36.0),
        }
    }
}

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
