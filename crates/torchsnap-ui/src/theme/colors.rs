// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The semantic colour tokens, light and dark: the roles the windows and
//! controls paint with, each a step of one of the Radix scales in
//! [`super::radix`].
//!
//! A role takes the step whose job it has (see `radix`), the same step in
//! both appearances, with two exceptions that make the dark theme read
//! like the light one: the dark surfaces sit one step above the light
//! ones, as the darkest steps make a window look too heavy, and the dark
//! selection is a warm grey, neutral 6 with a fifth of accent 6 over it,
//! as the orange step turns brown on a dark surface and plain grey
//! stands out too little from it. The scrim and the layers of a floating surface are
//! translucent and take no step.
//!
//! A role that the wire's `Color` also names (`text`, `hover`, `active`,
//! `divider`) has the wire's name, and the error scale is `danger` as on
//! the wire. `danger_text`, `border_input`, `track`, `row_hover`, `sidebar_selection`,
//! `sidebar_hover` and `text_selection` are the host's own.
//!
//! The contrast tests in `colors_tests.rs` list which text, error and
//! focus ring pairs reach WCAG 2.x (4.5:1 for text, 3:1 for the ring) and
//! name the ones that do not.

use gpui::{Hsla, WindowAppearance, rgba};

use super::radix::{ACCENT, DANGER, NEUTRAL, SUCCESS, WARNING};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    // Text
    pub text: Hsla,
    pub text_secondary: Hsla,
    /// Text that steps back, such as a hint or a caption.
    pub text_muted: Hsla,
    /// The placeholder of an empty text field or select, fainter than any
    /// text that is read.
    pub placeholder: Hsla,

    // Surfaces
    /// The background of a floating surface and of the window content.
    pub surface: Hsla,
    /// A surface set off from the one around it: a key cap, a sidebar, the
    /// card of a modal.
    pub surface_subtle: Hsla,
    pub hover: Hsla,
    pub active: Hsla,

    // Borders
    pub border: Hsla,
    pub border_input: Hsla,
    pub divider: Hsla,
    /// The unfilled part of a slider, the off track of a switch and the track
    /// of a progress bar: neutral 8, so the track stands off the surface in
    /// both appearances.
    pub track: Hsla,

    // Accent
    pub accent: Hsla,
    pub accent_hover: Hsla,
    /// Text in the accent colour, on the surface and on a faint tint of the
    /// accent. The fill keeps `accent`.
    pub accent_text: Hsla,
    /// Text and thumb colour on an accent or error fill.
    pub on_accent: Hsla,
    /// Background of the selected row.
    pub selection: Hsla,
    /// Background of a list row under the pointer: apart from the surface
    /// and, in dark, a step below `selection`, so a hovered row is not
    /// mistaken for the selected one.
    pub row_hover: Hsla,

    /// Background of the selected entry of a sidebar, painted over
    /// `surface_subtle`.
    pub sidebar_selection: Hsla,
    /// Background of a sidebar entry under the pointer, painted over
    /// `surface_subtle`.
    pub sidebar_hover: Hsla,
    /// The shadow of a whole sidebar name that lies over the page. Dark
    /// needs a stronger one, as black hardly shows on its surfaces.
    pub sidebar_name_shadow: Hsla,

    // Status and interaction
    /// The solid colour of an error: the fill of a destructive button, the
    /// tint and edge of an error banner, the border of a field with a
    /// problem.
    pub danger: Hsla,
    /// Text in the danger colour, and the icon that stands beside it.
    pub danger_text: Hsla,
    pub warning: Hsla,
    /// Text and tint of a positive state.
    pub success: Hsla,
    /// Background of selected text in the search field.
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
        Self::from_scales(false)
    }

    pub fn dark() -> Self {
        Self::from_scales(true)
    }

    fn from_scales(dark: bool) -> Self {
        let neutral = |step| NEUTRAL.step(step, dark);
        let accent = |step| ACCENT.step(step, dark);
        // Dark neutral 6 with a fifth of the accent's step 6 over it. Plain
        // grey is too close to the surface, and the accent step alone turns
        // brown.
        let warm_grey = neutral(6).blend(accent(6).opacity(0.2));
        // The dark surfaces sit one step above the light ones.
        let surface = |step: u8| neutral(if dark { step + 1 } else { step });
        Self {
            text: neutral(12),
            text_secondary: neutral(11),
            text_muted: neutral(11),
            placeholder: neutral(10),

            surface: surface(1),
            surface_subtle: surface(2),
            hover: surface(3),
            active: surface(4),

            border: neutral(6),
            border_input: neutral(7),
            divider: neutral(5),
            track: neutral(8),

            accent: accent(9),
            accent_hover: accent(10),
            accent_text: accent(11),
            on_accent: ACCENT.contrast(),
            selection: if dark { warm_grey } else { accent(3) },
            row_hover: neutral(3),
            sidebar_selection: if dark { warm_grey } else { accent(4) },
            sidebar_hover: if dark { neutral(4) } else { neutral(3) },
            sidebar_name_shadow: if dark {
                rgba(0x000000aa).into()
            } else {
                rgba(0x00000046).into()
            },

            danger: DANGER.step(9, dark),
            danger_text: DANGER.step(11, dark),
            warning: WARNING.step(9, dark),
            success: SUCCESS.step(11, dark),
            text_selection: accent(5),
            focus_ring: accent(10),
            modal_scrim: if dark {
                rgba(0x00000099).into()
            } else {
                rgba(0x00000066).into()
            },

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
