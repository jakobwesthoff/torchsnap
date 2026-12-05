// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The still picture of the launcher on the first page: the search row
//! with a typed query, two fuzzy-matched results and Snappy perched on
//! the card, built from the launcher's own parts.
//!
//! It is decoration, so nothing in it takes focus or answers a click. The
//! launcher's footer and a third result are left out: the page has to fit
//! the window's minimum height with its heading and text.

use std::sync::Arc;
use torchsnap_ui::icon::Icon;

use gpui::{App, IntoElement, ParentElement, RenderImage, Styled, div, prelude::*, px};

use crate::shared::launcher_parts::mascot::MascotPlacement;
use crate::shared::launcher_parts::{LauncherMascot, search_row};
use torchsnap_ui::layout::Card;
use torchsnap_ui::list::ListRow;
use torchsnap_ui::prelude::*;

/// The typed query, whose letters the results mark as matched.
pub const QUERY: &str = "gho";

/// The card's width.
pub const CARD_WIDTH: f32 = 440.0;

/// Snappy's size above the card.
pub const MASCOT_SIZE: f32 = 96.0;

/// How far Snappy's feet reach below the card's top edge.
const FEET_DEPTH: f32 = 10.0;

/// One canned result: its title with the char positions the query
/// matched, a subtitle and the hero icon.
pub struct Result {
    pub title: &'static str,
    pub matches: &'static [usize],
    pub subtitle: &'static str,
    pub icon: &'static str,
}

pub const RESULTS: [Result; 2] = [
    Result {
        title: "Ghostty",
        matches: &[0, 1, 2],
        subtitle: "/Applications/Ghostty.app",
        icon: "heroicons/command-line.svg",
    },
    Result {
        title: "Google Chrome",
        matches: &[0, 8, 10],
        subtitle: "/Applications/Google Chrome.app",
        icon: "heroicons/globe-alt.svg",
    },
];

/// Where Snappy stands: centred on the card, feet just inside its top
/// edge.
pub fn mascot_placement() -> MascotPlacement {
    MascotPlacement {
        left: (CARD_WIDTH - MASCOT_SIZE) / 2.0,
        top: FEET_DEPTH - MASCOT_SIZE,
        size: MASCOT_SIZE,
        anchor_from_right: None,
    }
}

/// The picture. `mascot` is Snappy's decoded image; without one the card
/// stands alone.
pub fn launcher_preview(mascot: Option<Arc<RenderImage>>, _cx: &App) -> impl IntoElement {
    let card = Card::new("welcome-preview-card")
        .w(px(CARD_WIDTH))
        .child(search_row(div().child(QUERY), None, "Close"))
        .children(RESULTS.iter().enumerate().map(|(index, result)| {
            ListRow::new(("welcome-preview-row", index), result.title)
                .title_matches(result.matches.to_vec())
                .subtitle(result.subtitle)
                .icon(Icon::hero_path(result.icon).list_box())
                .selected(index == 0)
        }));

    // The mascot stands above the card; the picture reserves the room it
    // takes there.
    let placement = mascot_placement();
    div()
        .debug_selector(|| "welcome-preview".into())
        .relative()
        .w(px(CARD_WIDTH))
        .mt(px(-placement.top))
        .child(card)
        .children(mascot.map(|image| LauncherMascot::new(image, placement, "", |_, _| {})))
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
