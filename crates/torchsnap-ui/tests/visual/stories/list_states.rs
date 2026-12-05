// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the empty state a list shows in place of its rows. The
//! sample texts are demo content, not strings of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};
use torchsnap_ui::icon::Icon;

use super::Story;
use torchsnap_ui::layout::EmptyState;
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("Empty state", "title only", empty_title).sized(420.0, 110.0),
    Story::new("Empty state", "description and icon", empty_full).sized(420.0, 170.0),
    Story::new("Empty state", "selected", empty_selected).sized(420.0, 140.0),
];

fn empty_title(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("story-empty-title", "No matches").into_any_element()
}

fn empty_full(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("story-empty-full", "No calculations yet")
        .description("Copied results show up here")
        // A 28 point glyph centred in a 36 point box, the size of a list
        // entry's icon.
        .icon(
            div()
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::hero_path("heroicons/clock.svg").size(28.)),
        )
        .into_any_element()
}

fn empty_selected(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("story-empty-selected", "Nothing to show")
        .description("Type to search the history")
        .selected(true)
        .into_any_element()
}
