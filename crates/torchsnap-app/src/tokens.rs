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
mod tests {
    use gpui::{TestAppContext, WindowAppearance};
    use torchsnap_ui::controls::FilterPill;
    use torchsnap_ui::theme::Colors;

    use super::*;

    /// WCAG relative luminance of an opaque colour.
    fn luminance(colour: gpui::Rgba) -> f32 {
        let linear = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
    }

    fn contrast(a: gpui::Rgba, b: gpui::Rgba) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `top` painted over the opaque `under`.
    fn over(top: Hsla, under: gpui::Rgba) -> gpui::Rgba {
        let top = gpui::Rgba::from(top);
        let mix = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
        let mut over = under;
        over.r = mix(top.r, under.r);
        over.g = mix(top.g, under.g);
        over.b = mix(top.b, under.b);
        over
    }

    fn both() -> [(Colors, AppColors); 2] {
        [
            (Colors::light(), AppColors::light()),
            (Colors::dark(), AppColors::dark()),
        ]
    }

    #[test]
    fn two_gadgets_get_different_dots_and_the_seventeenth_repeats_the_first() {
        for (_, colors) in both() {
            assert_ne!(colors.gadget_dot(0), colors.gadget_dot(1));
            assert_eq!(colors.gadget_dot(0), colors.gadget_dot(16));
            assert_eq!(colors.gadget_dot(5), colors.gadget_dot(21));
        }
    }

    #[test]
    fn the_sixteen_dots_are_all_different_in_both_appearances() {
        for (_, colors) in both() {
            for (i, a) in colors.gadget_dots.iter().enumerate() {
                for b in &colors.gadget_dots[i + 1..] {
                    assert_ne!(a, b);
                }
            }
        }
    }

    #[test]
    fn every_dot_reads_against_the_surface_as_a_graphic_in_both_appearances() {
        for (palette, colors) in both() {
            for (i, dot) in colors.gadget_dots.iter().enumerate() {
                let ratio = contrast(gpui::Rgba::from(*dot), gpui::Rgba::from(palette.surface));
                assert!(ratio >= 3.0, "dot {i} has a contrast of {ratio}");
            }
        }
    }

    #[test]
    fn the_emblem_has_no_rim_in_light_and_a_pale_one_in_dark() {
        let light = AppColors::light().emblem_rim;
        assert_eq!(light.a, 0.0, "the light surface needs no rim");

        let dark = AppColors::dark().emblem_rim;
        assert_eq!(dark.a, 0.75);
        let rim = gpui::Rgba::from(dark);
        let surface = gpui::Rgba::from(Colors::dark().surface);
        assert!(
            contrast(rim, surface) >= 3.0,
            "the rim stands out from the dark surface"
        );
    }

    #[test]
    fn the_day_divider_stands_out_from_the_rows_around_it_and_from_its_own_border() {
        for (palette, colors) in both() {
            let band = colors.console_day_divider;
            assert_ne!(band, palette.surface, "the band is not the list's surface");
            assert_ne!(band, palette.surface_hover, "nor a hovered row");
            assert_ne!(
                band, palette.border_divider,
                "nor the border above and below it"
            );
        }
    }

    #[test]
    fn the_day_divider_text_reads_on_its_band_in_both_appearances() {
        for (palette, colors) in both() {
            let band = gpui::Rgba::from(colors.console_day_divider);
            let ratio = contrast(over(palette.text_secondary, band), band);
            assert!(ratio >= 4.5, "{ratio}");
        }
    }

    #[test]
    fn the_log_levels_are_visible_in_both_appearances() {
        for (_, colors) in both() {
            for colour in [
                colors.log_error,
                colors.log_warn,
                colors.log_info,
                colors.log_debug,
                colors.log_trace,
            ] {
                assert!(colour.a > 0.0);
            }
        }
    }

    #[test]
    fn the_label_of_a_level_pill_reads_on_every_level_fill_in_both_themes() {
        for (palette, colors) in both() {
            let surface = gpui::Rgba::from(palette.surface);
            for tint in [
                colors.log_error,
                colors.log_warn,
                colors.log_info,
                colors.log_debug,
                colors.log_trace,
            ] {
                let pill = FilterPill::colors(&palette, Some(tint), true);
                let fill = over(pill.fill.expect("an active pill has a fill"), surface);
                let ratio = contrast(over(pill.text, fill), fill);
                assert!(ratio >= 4.5, "{ratio} for the tint {tint:?}");
            }
        }
    }

    #[gpui::test]
    fn the_colours_follow_the_appearance_of_the_installed_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert_eq!(AppColors::of(cx), AppColors::light());
            Theme::sync(WindowAppearance::Dark, cx);
            assert_eq!(AppColors::of(cx), AppColors::dark());
            Theme::sync(WindowAppearance::VibrantLight, cx);
            assert_eq!(AppColors::of(cx), AppColors::light());
        });
    }
}
