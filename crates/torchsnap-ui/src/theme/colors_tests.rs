// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_hovered_row_differs_from_the_surface_and_from_the_selected_row() {
    for colors in [Colors::light(), Colors::dark()] {
        assert_ne!(colors.row_hover, colors.surface);
        assert_ne!(colors.row_hover, colors.selection);
        assert_eq!(
            colors.row_hover.a, 1.0,
            "an opaque fill, so it covers the row"
        );
    }
}

#[test]
fn vibrant_appearances_use_their_plain_palette() {
    assert_eq!(
        Colors::for_appearance(WindowAppearance::VibrantDark),
        Colors::dark()
    );
    assert_eq!(
        Colors::for_appearance(WindowAppearance::VibrantLight),
        Colors::light()
    );
}

#[test]
fn extra_tokens_are_visible_in_both_appearances() {
    // Tokens the windows draw without a solid surface under them,
    // pinned against being fully transparent by accident.
    for colors in [Colors::light(), Colors::dark()] {
        for colour in [
            colors.error,
            colors.warning,
            colors.success,
            colors.focus_ring,
            colors.modal_scrim,
            colors.text_selection,
        ] {
            assert!(colour.a > 0.0);
        }
    }
}

// =========================================================
// Contrast
// =========================================================

use crate::test_support::contrast::{contrast, over};

/// The ratio of `fg` painted over the opaque `bg`.
fn ratio(fg: Hsla, bg: Hsla) -> f32 {
    let bg = gpui::Rgba::from(bg);
    contrast(over(fg, bg), bg)
}

fn both() -> [(&'static str, Colors); 2] {
    [("light", Colors::light()), ("dark", Colors::dark())]
}

/// The text colours, by token name.
fn text_tokens(colors: &Colors) -> [(&'static str, Hsla); 6] {
    [
        ("text_primary", colors.text_primary),
        ("text_secondary", colors.text_secondary),
        ("text_tertiary", colors.text_tertiary),
        ("text_muted", colors.text_muted),
        ("text_label", colors.text_label),
        ("placeholder", colors.placeholder),
    ]
}

/// The fills text sits on, other than the window surface. A selection
/// is translucent and sits on the surface.
fn other_surfaces(colors: &Colors) -> [(&'static str, Hsla); 7] {
    [
        ("surface_inset", colors.surface_inset),
        ("surface_sidebar", colors.surface_sidebar),
        ("surface_group", colors.surface_group),
        ("surface_hover", colors.surface_hover),
        ("surface_active", colors.surface_active),
        ("row_hover", colors.row_hover),
        (
            "selection",
            gpui::Hsla::from(over(colors.selection, gpui::Rgba::from(colors.surface))),
        ),
    ]
}

/// The selected sidebar entry and the one under the pointer must show
/// against the sidebar's fill. A fill cannot reach the 3:1 of WCAG
/// 1.4.11 there (that needs a fill darker than #767676 in light and
/// lighter than #7c7c7e in dark), so the floors are what the colours
/// reach, and the selected label also changes weight and colour.
#[test]
fn the_sidebar_states_show_against_the_sidebar_fill() {
    for (theme, colors, selected_floor) in [
        ("light", Colors::light(), 1.2),
        ("dark", Colors::dark(), 1.4),
    ] {
        let selected = ratio(colors.sidebar_selection, colors.surface_inset);
        let hover = ratio(colors.sidebar_hover, colors.surface_inset);
        assert!(
            selected >= selected_floor,
            "{theme} selected: {selected:.2} < {selected_floor}"
        );
        assert!(hover >= 1.1, "{theme} hover: {hover:.2} < 1.1");
        assert!(
            hover < selected,
            "{theme}: hover {hover:.2} is not below selected {selected:.2}"
        );
    }
}

#[test]
fn the_sidebar_labels_keep_their_text_contrast_on_every_state() {
    for (theme, colors) in both() {
        let inset = gpui::Rgba::from(colors.surface_inset);
        let selected = Hsla::from(over(colors.sidebar_selection, inset));
        let hovered = Hsla::from(over(colors.sidebar_hover, inset));
        for (name, fg, bg) in [
            ("text_primary on selected", colors.text_primary, selected),
            ("text_secondary on hover", colors.text_secondary, hovered),
            (
                "text_secondary on the sidebar",
                colors.text_secondary,
                colors.surface_inset,
            ),
        ] {
            let measured = ratio(fg, bg);
            assert!(measured >= 4.5, "{theme} {name}: {measured:.2} < 4.5");
        }
    }
}

#[test]
fn the_success_green_is_darker_in_light_and_lighter_in_dark() {
    let hex = |hex: u32| Hsla::from(rgb(hex));
    assert_eq!(Colors::light().success, hex(0x007a33));
    assert_eq!(Colors::dark().success, hex(0x05df72));
    assert_ne!(Colors::light().success, Colors::light().accent);
    assert_ne!(Colors::light().success, Colors::light().error);
}

#[test]
fn the_decided_colours_are_in_place() {
    let (light, dark) = (Colors::light(), Colors::dark());
    let hex = |hex: u32| Hsla::from(rgb(hex));
    assert_eq!(light.text_muted, hex(0x6e7787));
    assert_eq!(light.placeholder, hex(0x6e7787));
    assert_eq!(light.error, hex(0xe7000b));
    assert_eq!(light.focus_ring, hex(0x9c3900));
    assert_eq!(dark.text_muted, Hsla::from(rgba(0xffffff73)));
    assert_eq!(dark.placeholder, hex(0x818490));
    assert_eq!(dark.focus_ring, hex(0xffb86a));
    assert_eq!(light.sidebar_selection, Hsla::from(rgba(0xff690038)));
    assert_eq!(light.sidebar_hover, Hsla::from(rgba(0x0000000f)));
    assert_eq!(dark.sidebar_selection, Hsla::from(rgba(0xff690047)));
    assert_eq!(dark.sidebar_hover, Hsla::from(rgba(0xffffff12)));
}

/// The pairs that must reach their floor on the window surface: text
/// at 4.5:1 and the focus ring at 3:1 (WCAG 1.4.3, 1.4.11). Each
/// returns its name, foreground, background and floor.
fn required_pairs(theme: &str, colors: &Colors) -> Vec<(String, Hsla, Hsla, f32)> {
    let on =
        |name: &str, fg: Hsla, bg: Hsla, floor: f32| (format!("{theme} {name}"), fg, bg, floor);
    let mut pairs: Vec<_> = text_tokens(colors)
        .into_iter()
        .map(|(name, fg)| on(&format!("{name} on surface"), fg, colors.surface, 4.5))
        .collect();
    pairs.extend([
        on("error on surface", colors.error, colors.surface, 4.5),
        on("warning on surface", colors.warning, colors.surface, 4.5),
        on("success on surface", colors.success, colors.surface, 4.5),
        on(
            "success on selection",
            colors.success,
            gpui::Hsla::from(over(colors.selection, gpui::Rgba::from(colors.surface))),
            4.5,
        ),
        on(
            "success on surface_inset",
            colors.success,
            colors.surface_inset,
            4.5,
        ),
        on("on_accent on error", colors.on_accent, colors.error, 4.5),
        on("on_accent on accent", colors.on_accent, colors.accent, 4.5),
        on(
            "focus_ring on surface",
            colors.focus_ring,
            colors.surface,
            3.0,
        ),
        // The fills a ring is drawn on besides the surface: the sidebar
        // paints `surface_inset` and the modal card `surface_group`.
        on(
            "focus_ring on surface_inset",
            colors.focus_ring,
            colors.surface_inset,
            3.0,
        ),
        on(
            "focus_ring on surface_group",
            colors.focus_ring,
            colors.surface_group,
            3.0,
        ),
    ]);
    pairs
}

/// The pairs of `required_pairs` that miss their floor, with the ratio
/// each has now. A pair is on this list because it was decided to
/// stay below its floor: the white label on the brand orange stays as it is, the dark
/// theme's error keeps its value, the amber `warning` is a fill colour
/// that text on the light surface does not reach 4.5:1 with, and the dark muted text is white at
/// 45 %, just under 4.5:1. A pair that
/// reaches its floor must not be listed, and a listed one must keep
/// its ratio, so a change to either shows here.
const KNOWN_MISSES: &[(&str, f32)] = &[
    ("light on_accent on accent", 2.89),
    ("light warning on surface", 2.13),
    ("dark text_muted on surface", 4.45),
    ("dark error on surface", 4.47),
    ("dark on_accent on error", 3.81),
    ("dark on_accent on accent", 2.89),
];

#[test]
fn every_required_pair_reaches_its_floor_unless_it_is_a_known_miss() {
    for (theme, colors) in both() {
        for (name, fg, bg, floor) in required_pairs(theme, &colors) {
            let measured = ratio(fg, bg);
            match KNOWN_MISSES.iter().find(|(known, _)| *known == name) {
                Some((_, pinned)) => {
                    assert!(
                        measured < floor,
                        "{name} reaches {floor} now: {measured:.2}"
                    );
                    assert!(
                        (measured - pinned).abs() < 0.006,
                        "{name} was pinned at {pinned}, measured {measured:.3}"
                    );
                }
                None => assert!(measured >= floor, "{name}: {measured:.2} < {floor}"),
            }
        }
    }
}

/// Every text token on every other fill that stays below 4.5:1. The
/// decided muted and placeholder colours reach 4.5 on the window
/// surface only, and the dark muted text misses on every fill, so these
/// are the pairs a later palette change can improve.
const MISSES_ON_OTHER_SURFACES: &[&str] = &[
    "light text_tertiary on surface_sidebar 4.44",
    "light text_tertiary on surface_active 4.39",
    "light text_tertiary on row_hover 4.39",
    "light text_tertiary on selection 4.33",
    "light text_muted on surface_inset 4.32",
    "light text_muted on surface_sidebar 4.15",
    "light text_muted on surface_group 4.25",
    "light text_muted on surface_hover 4.32",
    "light text_muted on surface_active 4.10",
    "light text_muted on row_hover 4.10",
    "light text_muted on selection 4.04",
    "light placeholder on surface_inset 4.32",
    "light placeholder on surface_sidebar 4.15",
    "light placeholder on surface_group 4.25",
    "light placeholder on surface_hover 4.32",
    "light placeholder on surface_active 4.10",
    "light placeholder on row_hover 4.10",
    "light placeholder on selection 4.04",
    "dark text_tertiary on surface_active 4.18",
    "dark text_muted on surface_inset 4.10",
    "dark text_muted on surface_sidebar 4.35",
    "dark text_muted on surface_group 4.41",
    "dark text_muted on surface_hover 4.16",
    "dark text_muted on surface_active 3.69",
    "dark text_muted on row_hover 4.30",
    "dark text_muted on selection 4.16",
    "dark placeholder on surface_inset 3.74",
    "dark placeholder on surface_sidebar 4.26",
    "dark placeholder on surface_group 4.42",
    "dark placeholder on surface_hover 3.84",
    "dark placeholder on surface_active 3.05",
    "dark placeholder on row_hover 4.16",
    "dark placeholder on selection 3.84",
];

#[test]
fn text_on_the_other_fills_keeps_its_measured_misses() {
    let mut misses = Vec::new();
    for (theme, colors) in both() {
        for (token, fg) in text_tokens(&colors) {
            for (surface, bg) in other_surfaces(&colors) {
                let measured = ratio(fg, bg);
                if measured < 4.5 {
                    misses.push(format!("{theme} {token} on {surface} {measured:.2}"));
                }
            }
        }
    }
    let mut expected: Vec<String> = MISSES_ON_OTHER_SURFACES
        .iter()
        .map(|miss| (*miss).to_owned())
        .collect();
    misses.sort();
    expected.sort();
    assert_eq!(misses, expected);
}
