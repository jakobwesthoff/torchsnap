// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The colours only Torchsnap's windows use, beside the general tokens of
//! `torchsnap_ui::theme`: the console's log levels and the dots that tell
//! gadgets apart. They follow the appearance of the installed theme.

use gpui::{App, Hsla, rgb, rgba};
use torchsnap_ui::theme::{Appearance, Theme};

/// How many gadgets get a colour of their own before the colours repeat.
pub const GADGET_DOT_COUNT: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppColors {
    // The console's log levels: the text colours of
    // `src/devtools/console/LogItemRow.tsx` at `548d921b` (`text-red-400`, `text-amber-400`, `text-blue-400`). Debug and
    // trace have no colour in React; they take grey steps.
    pub log_error: Hsla,
    pub log_warn: Hsla,
    pub log_info: Hsla,
    pub log_debug: Hsla,
    pub log_trace: Hsla,

    /// The dots that tell the gadgets apart in the console, in the order
    /// they are handed out: neighbours differ in hue, and the hues of the
    /// log levels (red, amber, blue) come last so that the first gadgets
    /// are not mistaken for a level. Each is readable against the theme's
    /// `surface` as a graphic (3:1).
    pub gadget_dots: [Hsla; GADGET_DOT_COUNT],

    /// The rim round the Snappy emblem on the General page. The emblem's
    /// outline is near black and vanishes on the dark surface, so a pale
    /// rim keeps the ears and head readable; light has none.
    pub emblem_rim: Hsla,

    /// The band behind the console's date divider. It differs from the
    /// list's surface and from the divider's own border, and the
    /// theme's `text_secondary` reads on it at 4.5:1 or more.
    pub console_day_divider: Hsla,
}

impl AppColors {
    pub fn light() -> Self {
        let gray_400 = rgb(0x99a1af).into();
        Self {
            log_error: rgb(0xff6467).into(),
            log_warn: rgb(0xffb900).into(),
            log_info: rgb(0x51a2ff).into(),
            log_debug: gray_400,
            log_trace: rgb(0x6a7282).into(),

            // Tailwind's 600 steps, as the other tokens come from its palette,
            // with 700 for yellow, whose 600 is below 3:1 on white.
            gadget_dots: [
                rgb(0x9333ea).into(),
                rgb(0x0d9488).into(),
                rgb(0xdb2777).into(),
                rgb(0x65a30d).into(),
                rgb(0x0891b2).into(),
                rgb(0xc026d3).into(),
                rgb(0x16a34a).into(),
                rgb(0x4f46e5).into(),
                rgb(0xea580c).into(),
                rgb(0x059669).into(),
                rgb(0x0284c7).into(),
                rgb(0x7c3aed).into(),
                rgb(0xa16207).into(),
                rgb(0x2563eb).into(),
                rgb(0xd97706).into(),
                rgb(0xdc2626).into(),
            ],

            emblem_rim: gpui::transparent_black(),

            console_day_divider: rgb(0xe5e7eb).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            log_error: rgb(0xff6467).into(),
            log_warn: rgb(0xffb900).into(),
            log_info: rgb(0x51a2ff).into(),
            log_debug: rgba(0xffffff66).into(),
            log_trace: rgba(0xffffff40).into(),

            // The 400 steps, which keep their contrast on the dark surface.
            gadget_dots: [
                rgb(0xc084fc).into(),
                rgb(0x2dd4bf).into(),
                rgb(0xf472b6).into(),
                rgb(0xa3e635).into(),
                rgb(0x22d3ee).into(),
                rgb(0xe879f9).into(),
                rgb(0x4ade80).into(),
                rgb(0x818cf8).into(),
                rgb(0xfb923c).into(),
                rgb(0x34d399).into(),
                rgb(0x38bdf8).into(),
                rgb(0xa78bfa).into(),
                rgb(0xfacc15).into(),
                rgb(0x60a5fa).into(),
                rgb(0xfbbf24).into(),
                rgb(0xf87171).into(),
            ],

            emblem_rim: Hsla::from(rgb(0xf3efe2)).alpha(0.75),

            console_day_divider: rgb(0x262628).into(),
        }
    }

    /// The colours of the appearance the installed theme has.
    pub fn of(cx: &App) -> Self {
        match Theme::of(cx).appearance {
            Appearance::Light => Self::light(),
            Appearance::Dark => Self::dark(),
        }
    }

    /// The dot of the gadget at `position` in the sorted list of gadgets.
    /// The colours repeat after [`GADGET_DOT_COUNT`] gadgets.
    pub fn gadget_dot(&self, position: usize) -> Hsla {
        self.gadget_dots[position % GADGET_DOT_COUNT]
    }
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tests;
