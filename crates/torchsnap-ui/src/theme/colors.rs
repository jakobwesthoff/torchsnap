// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The semantic colour tokens, light and dark.
//!
//! The first group carries the tokens of `theme.css`, the stylesheet of
//! the React UI (Tailwind's oklch palette converted to sRGB). The rest
//! came from Tailwind utilities at the use sites of the React UI, or the
//! native UI needed them for the first time.
//!
//! The contrast tests at the end of this file list which text, error and
//! focus ring pairs reach WCAG 2.x (4.5:1 for text, 3:1 for the ring) and
//! name the ones that do not.

use gpui::{Hsla, WindowAppearance, rgb, rgba};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    // Text
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_muted: Hsla,
    /// Labels of form rows.
    pub text_label: Hsla,
    /// The placeholder of an empty text field. Dark mode takes a fixed
    /// grey, light mode the muted text.
    pub placeholder: Hsla,

    // Surfaces
    /// The background of a floating surface and of the window content.
    pub surface: Hsla,
    /// Key cap background.
    pub surface_inset: Hsla,
    pub surface_sidebar: Hsla,
    pub surface_group: Hsla,
    pub surface_hover: Hsla,
    pub surface_active: Hsla,

    // Borders
    pub border: Hsla,
    pub border_input: Hsla,
    pub border_divider: Hsla,
    pub border_hover: Hsla,

    // Accent
    pub accent: Hsla,
    pub accent_hover: Hsla,
    /// Text and thumb colour on an accent or error fill.
    pub on_accent: Hsla,
    pub accent_muted: Hsla,
    /// Background of the selected row.
    pub selection: Hsla,
    /// Background of a list row under the pointer: lighter than the
    /// surface and, in dark, darker than `selection`, so a hovered row is
    /// not mistaken for the selected one.
    pub row_hover: Hsla,

    /// Background of the selected entry of a sidebar, painted over
    /// `surface_inset`.
    pub sidebar_selection: Hsla,
    /// Background of a sidebar entry under the pointer, painted over
    /// `surface_inset`.
    pub sidebar_hover: Hsla,

    // Status and interaction, without a token in `theme.css`
    pub error: Hsla,
    pub warning: Hsla,
    /// Text and tint of a positive state. Reaches 4.5:1 on the surface
    /// and on the selected row in both appearances.
    pub success: Hsla,
    /// Background of selected text in the search field. The React
    /// launcher leaves it to the browser; this is accent at 25 % in
    /// light and 35 % in dark.
    pub text_selection: Hsla,
    /// The ring around a control focused from the keyboard.
    pub focus_ring: Hsla,
    /// Dims the window behind a modal.
    pub modal_scrim: Hsla,

    // Floating surfaces
    /// The inset top highlight of a floating surface.
    pub elevation_highlight: Hsla,
    /// The two drop shadows of a floating surface, near and far.
    pub elevation_shadow_near: Hsla,
    pub elevation_shadow_far: Hsla,
}

impl Colors {
    pub fn light() -> Self {
        let gray_muted = rgb(0x6e7787).into();
        let orange_500 = rgb(0xff6900).into();
        Self {
            text_primary: rgb(0x1e2939).into(),
            text_secondary: rgb(0x4a5565).into(),
            text_tertiary: rgb(0x6a7282).into(),
            text_muted: gray_muted,
            text_label: rgb(0x364153).into(),
            placeholder: gray_muted,

            surface: rgb(0xffffff).into(),
            surface_inset: rgb(0xf9fafb).into(),
            surface_sidebar: rgb(0xf8f5ef).into(),
            surface_group: rgb(0xfaf8f3).into(),
            surface_hover: rgb(0xf9fafb).into(),
            surface_active: rgb(0xf3f4f6).into(),

            border: rgb(0xe5e7eb).into(),
            border_input: rgb(0xd1d5dc).into(),
            border_divider: rgb(0xf3f4f6).into(),
            border_hover: rgb(0xd1d5dc).into(),

            accent: orange_500,
            accent_hover: rgb(0xf54a00).into(),
            on_accent: rgb(0xffffff).into(),
            accent_muted: rgb(0xff8904).into(),
            selection: rgba(0xff69001a).into(),
            row_hover: rgb(0xf3f4f6).into(),
            sidebar_selection: rgba(0xff690038).into(),
            sidebar_hover: rgba(0x0000000f).into(),

            error: rgb(0xe7000b).into(),
            warning: rgb(0xfe9a00).into(),
            success: rgb(0x007a33).into(),
            text_selection: rgba(0xff690040).into(),
            focus_ring: rgb(0x9c3900).into(),
            modal_scrim: rgba(0x00000066).into(),

            elevation_highlight: rgba(0xffffff0f).into(),
            elevation_shadow_near: rgba(0x0000001f).into(),
            elevation_shadow_far: rgba(0x00000029).into(),
        }
    }

    pub fn dark() -> Self {
        let orange_500 = rgb(0xff6900).into();
        Self {
            text_primary: rgb(0xffffff).into(),
            text_secondary: rgba(0xffffffb3).into(),
            text_tertiary: rgba(0xffffff80).into(),
            text_muted: rgba(0xffffff73).into(),
            text_label: rgba(0xffffffcc).into(),
            placeholder: rgb(0x818490).into(),

            surface: rgb(0x1c1c1e).into(),
            surface_inset: rgb(0x2c2c2e).into(),
            surface_sidebar: rgb(0x222224).into(),
            surface_group: rgb(0x1f1f21).into(),
            surface_hover: rgb(0x2a2a2c).into(),
            surface_active: rgb(0x3a3a3c).into(),

            border: rgb(0x3a3a3c).into(),
            border_input: rgb(0x48484a).into(),
            border_divider: rgb(0x2c2c2e).into(),
            border_hover: rgb(0x545456).into(),

            accent: orange_500,
            accent_hover: rgb(0xf54a00).into(),
            on_accent: rgb(0xffffff).into(),
            accent_muted: rgb(0xff8904).into(),
            selection: rgb(0x2a2a2c).into(),
            row_hover: rgb(0x242426).into(),
            sidebar_selection: rgba(0xff690047).into(),
            sidebar_hover: rgba(0xffffff12).into(),

            error: rgb(0xfb2c36).into(),
            warning: rgb(0xfe9a00).into(),
            success: rgb(0x05df72).into(),
            text_selection: rgba(0xff690059).into(),
            focus_ring: rgb(0xffb86a).into(),
            modal_scrim: rgba(0x00000099).into(),

            elevation_highlight: rgba(0xffffff0f).into(),
            elevation_shadow_near: rgba(0x0000001f).into(),
            elevation_shadow_far: rgba(0x00000029).into(),
        }
    }

    /// The vibrant variants are macOS's translucent chrome flavours of
    /// the same two looks.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
        }
    }
}

#[cfg(test)]
mod tests {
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
}
