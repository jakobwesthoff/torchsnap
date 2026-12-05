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
#[path = "colors_tests.rs"]
mod tests;
