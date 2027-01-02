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
            colors.danger,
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

use super::super::radix::ACCENT;
use crate::test_support::both_themes;
use crate::test_support::contrast::{contrast, over};
use torchsnap_ui_kit::tokens::Scale;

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
        ("text", colors.text),
        ("text_secondary", colors.text_secondary),
        ("text_muted", colors.text_muted),
    ]
}

/// The fills text sits on, other than the window surface.
fn other_surfaces(colors: &Colors) -> [(&'static str, Hsla); 5] {
    [
        ("surface_subtle", colors.surface_subtle),
        ("hover", colors.hover),
        ("active", colors.active),
        ("row_hover", colors.row_hover),
        ("selection", colors.selection),
    ]
}

/// The selected sidebar entry and the one under the pointer must show
/// against the sidebar's fill. A fill cannot reach the 3:1 of WCAG
/// 1.4.11 there, so the test pins what the colours reach, and the
/// selected label also changes weight and colour. The selected entry
/// stands out more than the one under the pointer, so a hovered entry
/// does not look selected.
#[test]
fn the_sidebar_states_show_against_the_sidebar_fill() {
    for (theme, colors, pinned_selected, pinned_hover) in [
        ("light", Colors::light(), 1.211, 1.082),
        ("dark", Colors::dark(), 1.414, 1.108),
    ] {
        let selected = ratio(colors.sidebar_selection, colors.surface_subtle);
        let hover = ratio(colors.sidebar_hover, colors.surface_subtle);
        assert!(
            selected > hover,
            "{theme}: selected {selected:.3} against hover {hover:.3}"
        );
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
            ("text on selected", colors.text, selected),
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
    assert_eq!(light.active, NEUTRAL.step(4, false));
    assert_eq!(dark.active, NEUTRAL.step(5, true));
}

/// Dark neutral 6 with the accent's step 6 at 20 % over it, `#433931`.
fn warm_grey() -> Hsla {
    use super::super::radix::{ACCENT, NEUTRAL};
    NEUTRAL
        .step(6, true)
        .blend(ACCENT.step(6, true).opacity(0.2))
}

#[test]
fn the_selection_is_orange_in_light_and_warm_grey_in_dark() {
    use super::super::radix::ACCENT;
    assert_eq!(Colors::light().selection, ACCENT.step(3, false));
    assert_eq!(Colors::dark().selection, warm_grey());
}

/// The steps that keep text readable, the same in both
/// appearances: muted text on the text step 11, the placeholder a step
/// fainter, error text on the text step of the red while error fills stay
/// on its solid step, and the focus ring on the accent's hover step.
#[test]
fn the_muted_placeholder_error_and_focus_roles_take_their_steps() {
    use super::super::radix::{ACCENT, DANGER, NEUTRAL};
    for (dark, colors) in [(false, Colors::light()), (true, Colors::dark())] {
        assert_eq!(colors.text_muted, NEUTRAL.step(11, dark));
        assert_eq!(colors.placeholder, NEUTRAL.step(10, dark));
        assert_eq!(colors.danger_text, DANGER.step(11, dark));
        assert_eq!(colors.accent_text, ACCENT.step(11, dark));
        assert_eq!(colors.accent, ACCENT.step(9, dark));
        assert_eq!(colors.danger, DANGER.step(9, dark));
        assert_eq!(colors.focus_ring, ACCENT.step(10, dark));
    }
}

#[test]
fn the_sidebar_selection_is_orange_4_in_light_and_warm_grey_in_dark_over_a_hover_on_grey() {
    use super::super::radix::{ACCENT, NEUTRAL};
    let (light, dark) = (Colors::light(), Colors::dark());
    assert_eq!(light.sidebar_selection, ACCENT.step(4, false));
    assert_eq!(light.sidebar_hover, NEUTRAL.step(3, false));
    assert_eq!(dark.sidebar_selection, warm_grey());
    assert_eq!(dark.sidebar_hover, NEUTRAL.step(4, true));
}

#[test]
fn a_whole_sidebar_name_throws_a_stronger_shadow_in_dark() {
    assert!(Colors::dark().sidebar_name_shadow.a > Colors::light().sidebar_name_shadow.a);
}

/// The pairs that must reach their floor on the window surface: text
/// at 4.5:1, and the focus ring and the error colour as a field's border
/// at 3:1 (WCAG 1.4.3, 1.4.11). Each returns its name, foreground,
/// background and floor.
fn required_pairs(theme: &str, colors: &Colors) -> Vec<(String, Hsla, Hsla, f32)> {
    let on =
        |name: &str, fg: Hsla, bg: Hsla, floor: f32| (format!("{theme} {name}"), fg, bg, floor);
    let mut pairs: Vec<_> = text_tokens(colors)
        .into_iter()
        .map(|(name, fg)| on(&format!("{name} on surface"), fg, colors.surface, 4.5))
        .collect();
    pairs.extend([
        on(
            "placeholder on surface",
            colors.placeholder,
            colors.surface,
            4.5,
        ),
        on(
            "danger_text on surface",
            colors.danger_text,
            colors.surface,
            4.5,
        ),
        // An error note under a settings field sits on the card.
        on(
            "danger_text on surface_subtle",
            colors.danger_text,
            colors.surface_subtle,
            4.5,
        ),
        on(
            "accent_text on surface",
            colors.accent_text,
            colors.surface,
            4.5,
        ),
        on(
            "accent_text on surface_subtle",
            colors.accent_text,
            colors.surface_subtle,
            4.5,
        ),
        on(
            "accent_text on selection",
            colors.accent_text,
            colors.selection,
            4.5,
        ),
        on("danger on surface", colors.danger, colors.surface, 3.0),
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
        on("on_accent on danger", colors.on_accent, colors.danger, 4.5),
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
    // A warning badge draws its own text and tint, which differ per theme.
    let theme = both_themes()
        .into_iter()
        .find(|candidate| candidate.colors == *colors)
        .expect("required_pairs gets the colours of one of the two themes");
    let (text, tint) = crate::controls::badge::colours(Scale::Warning, &theme);
    pairs.push(on(
        "warning badge text on its tint",
        text,
        Hsla::from(over(tint, gpui::Rgba::from(colors.surface))),
        4.5,
    ));
    // A tinted accent button writes in the accent's text step on its own
    // fills, at rest, under the pointer and pressed.
    let dark = theme.appearance == crate::theme::Appearance::Dark;
    for (state, step) in [("at rest", 3), ("hovered", 4), ("pressed", 5)] {
        pairs.push(on(
            &format!("tinted button text {state}"),
            ACCENT.step(11, dark),
            ACCENT.step(step, dark),
            4.5,
        ));
    }
    // The tints a badge, a banner and a link focus put under accent text,
    // painted over the surface: 10 % (banner action hover is 12 %), 15 %
    // and 20 %.
    for opacity in [0.1, 0.15, 0.2] {
        let tint = Hsla::from(over(
            colors.accent.opacity(opacity),
            gpui::Rgba::from(colors.surface),
        ));
        pairs.push(on(
            &format!("accent_text on accent at {opacity}"),
            colors.accent_text,
            tint,
            4.5,
        ));
    }
    pairs
}

/// The pairs of `required_pairs` that miss their floor, with the ratio
/// each has now. They stay below by decision: the placeholder is fainter
/// than read text, as Radix Themes sets it on step 10; white on the solid
/// accent and danger steps is Radix's contrast colour there; the amber
/// `warning` is a fill colour, not a text one; the text of a tinted button
/// takes the text step of a badge, which reads well on its fills. The green
/// success text on the light selection and on the light card is open, as is
/// the light accent text (orange step 11): 4.395 on the surface down to
/// 3.553 on the 20 % tint. A pair that reaches its floor must not be
/// listed, and a listed one must keep its ratio, so a change to either
/// shows here.
const KNOWN_MISSES: &[(&str, f32)] = &[
    ("light placeholder on surface", 3.695),
    ("light warning on surface", 1.538),
    ("light warning badge text on its tint", 3.960),
    ("light success on selection", 4.171),
    ("light success on surface_subtle", 4.480),
    ("light accent_text on surface", 4.395),
    ("light accent_text on surface_subtle", 4.283),
    ("light accent_text on selection", 3.987),
    ("light accent_text on accent at 0.1", 3.956),
    ("light accent_text on accent at 0.15", 3.750),
    ("light accent_text on accent at 0.2", 3.553),
    ("light tinted button text at rest", 3.987),
    ("light tinted button text hovered", 3.537),
    ("light tinted button text pressed", 3.186),
    ("light on_accent on danger", 3.914),
    ("light on_accent on accent", 2.971),
    ("dark placeholder on surface", 4.154),
    ("dark on_accent on danger", 3.914),
    ("dark on_accent on accent", 2.971),
];

#[test]
fn every_required_pair_reaches_its_floor_unless_it_is_a_known_miss() {
    // Every pair is checked before the test fails, so one run lists all
    // the pairs a palette change moves.
    let mut wrong = Vec::new();
    for (theme, colors) in both() {
        for (name, fg, bg, floor) in required_pairs(theme, &colors) {
            let measured = ratio(fg, bg);
            match KNOWN_MISSES.iter().find(|(known, _)| *known == name) {
                Some((_, pinned)) => {
                    if measured >= floor {
                        wrong.push(format!("{name} reaches {floor} now: {measured:.3}"));
                    } else if (measured - pinned).abs() >= 0.006 {
                        wrong.push(format!(
                            "{name} was pinned at {pinned}, measured {measured:.3}"
                        ));
                    }
                }
                None => {
                    if measured < floor {
                        wrong.push(format!("{name}: {measured:.3} < {floor}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Every text token on every other fill that stays below 4.5:1, with its
/// ratio, so a palette change that makes a pair miss shows here.
const MISSES_ON_OTHER_SURFACES: &[&str] = &[];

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

// =========================================================
// Control tracks
// =========================================================

/// The track of a control is a quiet shape against the surface: below the
/// 3:1 of WCAG non-text contrast on purpose, as the thumb and the filled
/// part carry the state. The slider's ratios are pinned, so a palette change
/// shows here.
#[test]
fn the_track_stands_off_the_surface_by_its_pinned_ratio() {
    for (theme, colors, pinned) in [
        ("light", Colors::light(), 1.87),
        ("dark", Colors::dark(), 2.80),
    ] {
        let measured = ratio(colors.track, colors.surface);
        assert!(
            (measured - pinned).abs() < 0.006,
            "{theme} track on surface was pinned at {pinned}, measured {measured:.3}"
        );
    }
}

#[test]
fn the_track_is_neutral_step_eight_in_both_appearances() {
    assert_eq!(Colors::light().track, NEUTRAL.step(8, false));
    assert_eq!(Colors::dark().track, NEUTRAL.step(8, true));
}
