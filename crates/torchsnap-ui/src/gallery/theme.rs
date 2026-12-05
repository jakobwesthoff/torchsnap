// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the theme itself.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use crate::theme;

pub const STORIES: &[Story] = &[Story::new("Theme", "palette", palette).sized(320.0, 140.0)];

/// Text on the card colour and one swatch per palette colour that is
/// drawn as a fill. It shows that fonts load and that both palettes reach
/// a story.
fn palette(_: &mut Window, cx: &mut App) -> AnyElement {
    let palette = theme::palette(cx);
    let swatch = |colour| div().size(px(32.)).bg(colour);
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_color(palette.text_primary)
                .child("Primary text on the card"),
        )
        .child(
            div()
                .text_color(palette.text_secondary)
                .child("Secondary text on the card"),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(swatch(palette.surface_inset))
                .child(swatch(palette.border))
                .child(swatch(palette.accent))
                .child(swatch(palette.selection))
                .child(swatch(palette.error)),
        )
        .into_any_element()
}
