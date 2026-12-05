// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The colour scales of the theme, from Radix Colors 3.0.0
//! (https://github.com/radix-ui/colors). The step values are copies of
//! its sRGB scales, under the MIT License in `LICENSE` beside this file.
//!
//! A scale has twelve steps, each with a job: 1 and 2 are backgrounds, 3
//! to 5 the fills of an element at rest, under the pointer and pressed, 6
//! to 8 borders, 9 and 10 the solid colour and its hover, 11 and 12 text.
//! Light and dark have their own values for every step, so a step keeps
//! its job and its contrast in both appearances: step 12 is dark text on
//! light backgrounds and light text on dark ones.

use gpui::{Hsla, rgb};

/// One colour scale: its twelve steps in each appearance, step `n` at
/// index `n - 1`, and the text colour on its solid step 9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    pub light: [u32; 12],
    pub dark: [u32; 12],
    pub contrast: u32,
}

impl Scale {
    /// Step `step`, 1 to 12, in the light or the dark appearance.
    pub fn step(&self, step: u8, dark: bool) -> Hsla {
        let steps = if dark { &self.dark } else { &self.light };
        let index = usize::from(step.clamp(1, 12) - 1);
        rgb(steps[index]).into()
    }

    /// The colour of text and icons on step 9, the same in both
    /// appearances as step 9 is.
    pub fn contrast(&self) -> Hsla {
        rgb(self.contrast).into()
    }
}

// The table copies the sRGB `--<scale>-<step>` values of `<scale>.css` and
// `<scale>-dark.css` in the npm package @radix-ui/colors 3.0.0. The
// contrast colours are the ones Radix Themes 3.1.6 sets as
// `--<scale>-contrast`: white, and a dark one on the bright amber.

/// Radix `gray`: the neutral greys of surfaces, borders and text.
pub const NEUTRAL: Scale = Scale {
    light: [
        0xfcfcfc, 0xf9f9f9, 0xf0f0f0, 0xe8e8e8, 0xe0e0e0, 0xd9d9d9, 0xcecece, 0xbbbbbb, 0x8d8d8d,
        0x838383, 0x646464, 0x202020,
    ],
    dark: [
        0x111111, 0x191919, 0x222222, 0x2a2a2a, 0x313131, 0x3a3a3a, 0x484848, 0x606060, 0x6e6e6e,
        0x7b7b7b, 0xb4b4b4, 0xeeeeee,
    ],
    contrast: 0xffffff,
};

/// Radix `orange`: the brand accent.
pub const ACCENT: Scale = Scale {
    light: [
        0xfefcfb, 0xfff7ed, 0xffefd6, 0xffdfb5, 0xffd19a, 0xffc182, 0xf5ae73, 0xec9455, 0xf76b15,
        0xef5f00, 0xcc4e00, 0x582d1d,
    ],
    dark: [
        0x17120e, 0x1e160f, 0x331e0b, 0x462100, 0x562800, 0x66350c, 0x7e451d, 0xa35829, 0xf76b15,
        0xff801f, 0xffa057, 0xffe0c2,
    ],
    contrast: 0xffffff,
};

/// Radix `red`: errors and destructive actions.
pub const DANGER: Scale = Scale {
    light: [
        0xfffcfc, 0xfff7f7, 0xfeebec, 0xffdbdc, 0xffcdce, 0xfdbdbe, 0xf4a9aa, 0xeb8e90, 0xe5484d,
        0xdc3e42, 0xce2c31, 0x641723,
    ],
    dark: [
        0x191111, 0x201314, 0x3b1219, 0x500f1c, 0x611623, 0x72232d, 0x8c333a, 0xb54548, 0xe5484d,
        0xec5d5e, 0xff9592, 0xffd1d9,
    ],
    contrast: 0xffffff,
};

/// Radix `amber`: warnings.
pub const WARNING: Scale = Scale {
    light: [
        0xfefdfb, 0xfefbe9, 0xfff7c2, 0xffee9c, 0xfbe577, 0xf3d673, 0xe9c162, 0xe2a336, 0xffc53d,
        0xffba18, 0xab6400, 0x4f3422,
    ],
    dark: [
        0x16120c, 0x1d180f, 0x302008, 0x3f2700, 0x4d3000, 0x5c3d05, 0x714f19, 0x8f6424, 0xffc53d,
        0xffd60a, 0xffca16, 0xffe7b3,
    ],
    contrast: 0x21201c,
};

/// Radix `green`: positive states.
pub const SUCCESS: Scale = Scale {
    light: [
        0xfbfefc, 0xf4fbf6, 0xe6f6eb, 0xd6f1df, 0xc4e8d1, 0xadddc0, 0x8eceaa, 0x5bb98b, 0x30a46c,
        0x2b9a66, 0x218358, 0x193b2d,
    ],
    dark: [
        0x0e1512, 0x121b17, 0x132d21, 0x113b29, 0x174933, 0x20573e, 0x28684a, 0x2f7c57, 0x30a46c,
        0x33b074, 0x3dd68c, 0xb1f1cb,
    ],
    contrast: 0xffffff,
};

/// Radix `blue`: information.
pub const INFO: Scale = Scale {
    light: [
        0xfbfdff, 0xf4faff, 0xe6f4fe, 0xd5efff, 0xc2e5ff, 0xacd8fc, 0x8ec8f6, 0x5eb1ef, 0x0090ff,
        0x0588f0, 0x0d74ce, 0x113264,
    ],
    dark: [
        0x0d1520, 0x111927, 0x0d2847, 0x003362, 0x004074, 0x104d87, 0x205d9e, 0x2870bd, 0x0090ff,
        0x3b9eff, 0x70b8ff, 0xc2e6ff,
    ],
    contrast: 0xffffff,
};
