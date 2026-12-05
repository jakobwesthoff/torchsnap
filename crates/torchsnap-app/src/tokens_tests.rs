// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, WindowAppearance};
use torchsnap_ui::controls::FilterPill;
use torchsnap_ui::primitive::style::tint;
use torchsnap_ui::theme::Colors;
use torchsnap_ui::theme::radix::{DANGER, INFO, NEUTRAL, WARNING};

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
        assert_ne!(band, palette.hover, "nor a hovered row");
        assert_ne!(band, palette.divider, "nor the border above and below it");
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

/// The error, warn and info colours are one step of their scale in both
/// appearances (the steps 9 to 11 are the solid and text steps; each of
/// these is the one nearest the former Tailwind 400 colours in both
/// appearances), and the light debug and trace colours are two steps of
/// the neutral scale, trace the darker so that the two stay apart.
#[test]
fn the_log_levels_are_steps_of_the_scales() {
    for (dark, colors) in [(false, AppColors::light()), (true, AppColors::dark())] {
        assert_eq!(colors.log_error, DANGER.step(9, dark), "error, dark {dark}");
        assert_eq!(colors.log_warn, WARNING.step(10, dark), "warn, dark {dark}");
        assert_eq!(colors.log_info, INFO.step(10, dark), "info, dark {dark}");
    }
    let light = AppColors::light();
    assert_eq!(light.log_debug, NEUTRAL.step(9, false));
    assert_eq!(light.log_trace, NEUTRAL.step(11, false));
}

/// The dark debug and trace are the text role at the translucency the
/// console has always given them: 0x66 and 0x40 of 0xff.
#[test]
fn the_dark_debug_and_trace_are_the_text_role_at_their_old_alpha() {
    let text = Colors::dark().text;
    let dark = AppColors::dark();
    assert_eq!(dark.log_debug, tint(text, f32::from(0x66_u8) / 255.0));
    assert_eq!(dark.log_trace, tint(text, f32::from(0x40_u8) / 255.0));
    assert_eq!(
        (dark.log_debug.h, dark.log_debug.s, dark.log_debug.l),
        (text.h, text.s, text.l)
    );
}

/// Trace is fainter than debug in dark and, as it always was, darker than
/// debug in light, so a level can be told from its neighbour in a row.
#[test]
fn debug_and_trace_differ_in_both_appearances() {
    for (_, colors) in both() {
        assert_ne!(colors.log_debug, colors.log_trace);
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
