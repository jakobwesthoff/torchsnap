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
fn text_tokens(colors: &Colors) -> [(&'static str, Hsla); 3] {
    [
        ("text_primary", colors.text_primary),
        ("text_secondary", colors.text_secondary),
        ("text_muted", colors.text_muted),
    ]
}

/// The fills text sits on, other than the window surface.
fn other_surfaces(colors: &Colors) -> [(&'static str, Hsla); 5] {
    [
        ("surface_subtle", colors.surface_subtle),
        ("surface_hover", colors.surface_hover),
        ("surface_active", colors.surface_active),
        ("row_hover", colors.row_hover),
        ("selection", colors.selection),
    ]
}

/// The selected sidebar entry and the one under the pointer must show
/// against the sidebar's fill. A fill cannot reach the 3:1 of WCAG
/// 1.4.11 there, so the test pins what the colours reach, and the
/// selected label also changes weight and colour. In light the entry
/// under the pointer stands out more than the selected one, which is
/// open: a later palette change puts the selection above the hover.
#[test]
fn the_sidebar_states_show_against_the_sidebar_fill() {
    for (theme, colors, pinned_selected, pinned_hover) in [
        ("light", Colors::light(), 1.074, 1.164),
        ("dark", Colors::dark(), 1.223, 1.108),
    ] {
        let selected = ratio(colors.sidebar_selection, colors.surface_subtle);
        let hover = ratio(colors.sidebar_hover, colors.surface_subtle);
        assert!(
            (selected - pinned_selected).abs() < 0.006,
            "{theme} selected: {selected:.3}, pinned at {pinned_selected}"
        );
        assert!(
            (hover - pinned_hover).abs() < 0.006,
            "{theme} hover: {hover:.3}, pinned at {pinned_hover}"
        );
    }
}

#[test]
fn the_sidebar_labels_keep_their_text_contrast_on_every_state() {
    for (theme, colors) in both() {
        let sidebar = gpui::Rgba::from(colors.surface_subtle);
        let selected = Hsla::from(over(colors.sidebar_selection, sidebar));
        let hovered = Hsla::from(over(colors.sidebar_hover, sidebar));
        for (name, fg, bg) in [
            ("text_primary on selected", colors.text_primary, selected),
            ("text_secondary on hover", colors.text_secondary, hovered),
            (
                "text_secondary on the sidebar",
                colors.text_secondary,
                colors.surface_subtle,
            ),
        ] {
            let measured = ratio(fg, bg);
            assert!(measured >= 4.5, "{theme} {name}: {measured:.2} < 4.5");
        }
    }
}

#[test]
fn the_dark_surfaces_sit_one_step_above_the_light_ones() {
    use super::super::radix::NEUTRAL;
    let (light, dark) = (Colors::light(), Colors::dark());
    assert_eq!(light.surface, NEUTRAL.step(1, false));
    assert_eq!(dark.surface, NEUTRAL.step(2, true));
    assert_eq!(light.surface_active, NEUTRAL.step(4, false));
    assert_eq!(dark.surface_active, NEUTRAL.step(5, true));
}

#[test]
fn the_selection_is_orange_in_light_and_grey_in_dark() {
    use super::super::radix::{ACCENT, NEUTRAL};
    assert_eq!(Colors::light().selection, ACCENT.step(3, false));
    assert_eq!(Colors::dark().selection, NEUTRAL.step(4, true));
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
            colors.selection,
            4.5,
        ),
        on(
            "success on surface_subtle",
            colors.success,
            colors.surface_subtle,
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
        // The fill a ring is drawn on besides the surface: the sidebar and
        // the modal card paint `surface_subtle`.
        on(
            "focus_ring on surface_subtle",
            colors.focus_ring,
            colors.surface_subtle,
            3.0,
        ),
    ]);
    pairs
}

/// The pairs of `required_pairs` that miss their floor, with the ratio
/// each has now. White on the solid accent and danger steps, and the amber
/// `warning` as text, stay below by decision: amber is a fill colour. The
/// others are open, as the Radix steps their roles take fall short where
/// the theme's earlier values did not. A pair that reaches its floor must
/// not be listed, and a listed one must keep its ratio, so a change to
/// either shows here.
const KNOWN_MISSES: &[(&str, f32)] = &[
    ("light text_muted on surface", 3.695),
    ("light error on surface", 3.815),
    ("light warning on surface", 1.538),
    ("light success on selection", 4.171),
    ("light success on surface_subtle", 4.480),
    ("light on_accent on error", 3.914),
    ("light on_accent on accent", 2.971),
    ("light focus_ring on surface", 2.291),
    ("light focus_ring on surface_subtle", 2.233),
    ("dark text_muted on surface", 4.154),
    ("dark error on surface", 4.492),
    ("dark on_accent on error", 3.914),
    ("dark on_accent on accent", 2.971),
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

/// Every text token on every other fill that stays below 4.5:1: the muted
/// text, which misses on the window surface already. These are the pairs
/// a later palette change can improve.
const MISSES_ON_OTHER_SURFACES: &[&str] = &[
    "light text_muted on surface_subtle 3.60",
    "light text_muted on surface_hover 3.33",
    "light text_muted on surface_active 3.09",
    "light text_muted on row_hover 3.33",
    "light text_muted on selection 3.35",
    "dark text_muted on surface_subtle 3.76",
    "dark text_muted on surface_hover 3.39",
    "dark text_muted on surface_active 3.07",
    "dark text_muted on row_hover 3.76",
    "dark text_muted on selection 3.39",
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
