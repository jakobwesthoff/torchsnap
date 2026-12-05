// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The semantic colour tokens, light and dark.
//!
//! The first group carries the tokens of `theme.css`, the stylesheet of
//! the React UI (Tailwind's oklch palette converted to sRGB). The rest
//! came from Tailwind utilities at the use sites of the React UI, or the
//! native UI needed them for the first time.

use gpui::{Hsla, WindowAppearance, rgb, rgba};

/// How many gadgets get a colour of their own before the colours repeat.
pub const GADGET_DOT_COUNT: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    // Text
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_muted: Hsla,
    /// Labels of form rows.
    pub text_label: Hsla,
    /// The search field's placeholder. Dark mode overrides it in
    /// `theme.css` with a fixed grey, light mode takes the muted text.
    pub placeholder: Hsla,

    // Surfaces
    /// The card's background.
    pub surface: Hsla,
    /// Key cap background.
    pub surface_inset: Hsla,
    pub surface_sidebar: Hsla,
    pub surface_group: Hsla,
    pub surface_hover: Hsla,
    pub surface_active: Hsla,

    /// The sidebar's two drop shadows, near (`0 2px 8px`) and far
    /// (`0 1px 2px`).
    pub sidebar_shadow_near: Hsla,
    pub sidebar_shadow_far: Hsla,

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

    // Status and interaction, without a token in `theme.css`
    pub error: Hsla,
    pub warning: Hsla,
    /// Background of selected text in the search field. The React
    /// launcher leaves it to the browser; this is accent at 25 % in
    /// light and 35 % in dark.
    pub text_selection: Hsla,
    /// The ring around a control focused from the keyboard.
    pub focus_ring: Hsla,
    /// Dims the window behind a modal.
    pub modal_scrim: Hsla,

    // The console's log levels: the text colours of `LogItemRow.tsx`
    // (`text-red-400`, `text-amber-400`, `text-blue-400`). Debug and
    // trace have no colour in React; they take grey steps.
    pub log_error: Hsla,
    pub log_warn: Hsla,
    pub log_info: Hsla,
    pub log_debug: Hsla,
    pub log_trace: Hsla,

    /// The dots that tell the gadgets apart in the console, in the order
    /// they are handed out: neighbours differ in hue, and the hues of the
    /// log levels (red, amber, blue) come last so that the first gadgets
    /// are not mistaken for a level. Each is readable against `surface`
    /// as a graphic (3:1).
    pub gadget_dots: [Hsla; GADGET_DOT_COUNT],

    // The launcher card
    /// The card's inset top highlight.
    pub card_highlight: Hsla,
    /// The card's two drop shadows, near and far.
    pub card_shadow_near: Hsla,
    pub card_shadow_far: Hsla,
}

impl Colors {
    pub fn light() -> Self {
        let gray_400 = rgb(0x99a1af).into();
        let orange_500 = rgb(0xff6900).into();
        Self {
            text_primary: rgb(0x1e2939).into(),
            text_secondary: rgb(0x4a5565).into(),
            text_tertiary: rgb(0x6a7282).into(),
            text_muted: gray_400,
            text_label: rgb(0x364153).into(),
            placeholder: gray_400,

            surface: rgb(0xffffff).into(),
            surface_inset: rgb(0xf9fafb).into(),
            surface_sidebar: rgb(0xf8f5ef).into(),
            surface_group: rgb(0xfaf8f3).into(),
            surface_hover: rgb(0xf9fafb).into(),
            surface_active: rgb(0xf3f4f6).into(),

            sidebar_shadow_near: rgba(0x0000000f).into(),
            sidebar_shadow_far: rgba(0x0000000a).into(),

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

            error: rgb(0xfb2c36).into(),
            warning: rgb(0xfe9a00).into(),
            text_selection: rgba(0xff690040).into(),
            focus_ring: orange_500,
            modal_scrim: rgba(0x00000066).into(),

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

            card_highlight: rgba(0xffffff0f).into(),
            card_shadow_near: rgba(0x0000001f).into(),
            card_shadow_far: rgba(0x00000029).into(),
        }
    }

    pub fn dark() -> Self {
        let orange_500 = rgb(0xff6900).into();
        Self {
            text_primary: rgb(0xffffff).into(),
            text_secondary: rgba(0xffffffb3).into(),
            text_tertiary: rgba(0xffffff80).into(),
            text_muted: rgba(0xffffff66).into(),
            text_label: rgba(0xffffffcc).into(),
            placeholder: rgb(0x6a6c75).into(),

            surface: rgb(0x1c1c1e).into(),
            surface_inset: rgb(0x2c2c2e).into(),
            surface_sidebar: rgb(0x222224).into(),
            surface_group: rgb(0x1f1f21).into(),
            surface_hover: rgb(0x2a2a2c).into(),
            surface_active: rgb(0x3a3a3c).into(),

            sidebar_shadow_near: rgba(0x00000066).into(),
            sidebar_shadow_far: rgba(0x00000040).into(),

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

            error: rgb(0xfb2c36).into(),
            warning: rgb(0xfe9a00).into(),
            text_selection: rgba(0xff690059).into(),
            focus_ring: orange_500,
            modal_scrim: rgba(0x00000099).into(),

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

            card_highlight: rgba(0xffffff0f).into(),
            card_shadow_near: rgba(0x0000001f).into(),
            card_shadow_far: rgba(0x00000029).into(),
        }
    }

    /// The dot of the gadget at `position` in the sorted list of gadgets.
    /// The colours repeat after [`GADGET_DOT_COUNT`] gadgets.
    pub fn gadget_dot(&self, position: usize) -> Hsla {
        self.gadget_dots[position % GADGET_DOT_COUNT]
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

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a.into()), luminance(b.into()));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn two_gadgets_get_different_dots_and_the_seventeenth_repeats_the_first() {
        for colors in [Colors::light(), Colors::dark()] {
            assert_ne!(colors.gadget_dot(0), colors.gadget_dot(1));
            assert_eq!(colors.gadget_dot(0), colors.gadget_dot(16));
            assert_eq!(colors.gadget_dot(5), colors.gadget_dot(21));
        }
    }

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
    fn the_sixteen_dots_are_all_different_in_both_appearances() {
        for colors in [Colors::light(), Colors::dark()] {
            for (i, a) in colors.gadget_dots.iter().enumerate() {
                for b in &colors.gadget_dots[i + 1..] {
                    assert_ne!(a, b);
                }
            }
        }
    }

    #[test]
    fn every_dot_reads_against_the_surface_as_a_graphic_in_both_appearances() {
        for colors in [Colors::light(), Colors::dark()] {
            for (i, dot) in colors.gadget_dots.iter().enumerate() {
                let ratio = contrast(*dot, colors.surface);
                assert!(ratio >= 3.0, "dot {i} has a contrast of {ratio}");
            }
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
                colors.focus_ring,
                colors.modal_scrim,
                colors.text_selection,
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
}
