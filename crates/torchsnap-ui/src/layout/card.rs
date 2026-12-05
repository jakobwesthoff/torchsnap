// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A floating surface: the surface colour, 16 px corners and four shadow
//! layers (a hairline border, an inset highlight and a near and a far
//! drop shadow), children in a column, clipped to the corners.
//!
//! The caller sizes and positions it and attaches handlers through the
//! usual style and interaction methods; the card adds its look on top.

use gpui::{
    AnyElement, App, BoxShadow, Div, ElementId, Interactivity, Pixels, Stateful, StyleRefinement,
    Window, div, point, prelude::*, px,
};

use crate::theme::{self, Colors};

#[derive(IntoElement)]
pub struct Card {
    base: Stateful<Div>,
}

impl Card {
    /// The radius of the card's corners, for a layer drawn over the card.
    pub fn corner_radius(cx: &App) -> Pixels {
        crate::theme::metrics(cx).radius_2xl
    }

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { base: div().id(id) }
    }
}

impl Styled for Card {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Card {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

impl RenderOnce for Card {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        self.base
            .flex()
            .flex_col()
            .rounded(Self::corner_radius(cx))
            .bg(palette.surface)
            .shadow(card_shadow(&palette))
            .overflow_hidden()
    }
}

/// The four layers in CSS order, where the first paints on top.
fn card_shadow(palette: &Colors) -> Vec<BoxShadow> {
    let mut layers = vec![
        BoxShadow::new(px(0.), px(0.), palette.border).spread_radius(px(1.)),
        BoxShadow {
            color: palette.elevation_highlight,
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        },
        BoxShadow::new(px(0.), px(4.), palette.elevation_shadow_near).blur_radius(px(16.)),
        BoxShadow::new(px(0.), px(16.), palette.elevation_shadow_far).blur_radius(px(48.)),
    ];
    // GPUI paints the list in order, so the bottom layer goes first.
    layers.reverse();
    layers
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
