// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's colours, light and dark, from the gadget SDK's theme
//! (`packages/gadget-sdk/theme.css`; Tailwind's oklch values converted to
//! sRGB). The palette lives in a GPUI global that follows the OS
//! appearance; the WebView launcher's own theme preference sits in its
//! `localStorage`, out of reach for a native build.

pub mod colors;
pub mod metrics;

use gpui::{App, Global, Hsla, WindowAppearance, rgb, rgba};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub placeholder: Hsla,
    /// The card's background.
    pub surface: Hsla,
    /// Key cap background.
    pub surface_inset: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    /// Background of the selected row.
    pub selection: Hsla,
    pub error: Hsla,
    /// Background of selected text in the search field. The React
    /// launcher leaves it to the browser; this is accent at 25 %.
    pub text_selection: Hsla,
    /// The card's inset top highlight.
    pub card_highlight: Hsla,
    /// The card's two drop shadows, near and far.
    pub card_shadow_near: Hsla,
    pub card_shadow_far: Hsla,
    /// The ring around a control focused from the keyboard.
    pub focus_ring: Hsla,
    /// Background of a hovered quiet control (`--color-surface-hover`).
    pub surface_hover: Hsla,
    /// Background of a pressed quiet control (`--color-surface-active`).
    pub surface_active: Hsla,
    /// Background of a hovered or pressed accent control (`--color-accent-hover`).
    pub accent_hover: Hsla,
    /// Text and thumb colour on an accent or error fill.
    pub on_accent: Hsla,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            text_primary: rgb(0x1e2939).into(),
            text_secondary: rgb(0x4a5565).into(),
            text_muted: rgb(0x99a1af).into(),
            placeholder: rgb(0x99a1af).into(),
            surface: rgb(0xffffff).into(),
            surface_inset: rgb(0xf9fafb).into(),
            border: rgb(0xe5e7eb).into(),
            accent: rgb(0xff6900).into(),
            selection: rgba(0xff69001a).into(),
            error: rgb(0xfb2c36).into(),
            text_selection: rgba(0xff690040).into(),
            card_highlight: rgba(0xffffff0f).into(),
            card_shadow_near: rgba(0x0000001f).into(),
            card_shadow_far: rgba(0x00000029).into(),
            focus_ring: rgb(0xff6900).into(),
            surface_hover: rgb(0xf9fafb).into(),
            surface_active: rgb(0xf3f4f6).into(),
            accent_hover: rgb(0xf54a00).into(),
            on_accent: rgb(0xffffff).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            text_primary: rgb(0xffffff).into(),
            text_secondary: rgba(0xffffffb3).into(),
            text_muted: rgba(0xffffff66).into(),
            placeholder: rgb(0x6a6c75).into(),
            surface: rgb(0x1c1c1e).into(),
            surface_inset: rgb(0x2c2c2e).into(),
            border: rgb(0x3a3a3c).into(),
            accent: rgb(0xff6900).into(),
            selection: rgb(0x2a2a2c).into(),
            error: rgb(0xfb2c36).into(),
            text_selection: rgba(0xff690059).into(),
            card_highlight: rgba(0xffffff0f).into(),
            card_shadow_near: rgba(0x0000001f).into(),
            card_shadow_far: rgba(0x00000029).into(),
            focus_ring: rgb(0xff6900).into(),
            surface_hover: rgb(0x2a2a2c).into(),
            surface_active: rgb(0x3a3a3c).into(),
            accent_hover: rgb(0xf54a00).into(),
            on_accent: rgb(0xffffff).into(),
        }
    }

    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
        }
    }
}

struct ActivePalette(Palette);

impl Global for ActivePalette {}

/// Installs the palette of the system's appearance, the start step of
/// this module.
pub fn init(cx: &mut App) {
    set_appearance(cx.window_appearance(), cx);
}

/// Installs the palette for `appearance` and redraws every window, since a
/// changed global notifies no view by itself.
pub fn set_appearance(appearance: WindowAppearance, cx: &mut App) {
    cx.set_global(ActivePalette(Palette::for_appearance(appearance)));
    cx.refresh_windows();
}

pub fn palette(cx: &App) -> Palette {
    cx.try_global::<ActivePalette>()
        .map_or_else(Palette::light, |active| active.0)
}
