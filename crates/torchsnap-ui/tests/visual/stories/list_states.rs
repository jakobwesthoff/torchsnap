// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the parts a gadget view's list adds to the result list:
//! row accessories, section headers and the empty state. The sample texts
//! are demo content, not strings of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};
use torchsnap_ui::icon::Icon;

use super::Story;
use torchsnap_ui::controls::{Badge, Tone};
use torchsnap_ui::layout::EmptyState;
use torchsnap_ui::list::{ListRow, SectionHeader};
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("List row", "accessories", row_accessories).sized(420.0, 80.0),
    Story::new("Section header", "above a row", section_header).sized(420.0, 110.0),
    Story::new("Empty state", "title only", empty_title).sized(420.0, 110.0),
    Story::new("Empty state", "description and icon", empty_full).sized(420.0, 170.0),
    Story::new("Empty state", "selected", empty_selected).sized(420.0, 140.0),
];

fn row_accessories(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-accessories", "2 * (3 + 4)")
        .subtitle("14")
        .icon(Icon::hero_path("heroicons/clock.svg").list_box())
        .spoken_accessory(
            "beta",
            Badge::new("story-row-accessories-badge", "beta").tone(Tone::Accent),
        )
        .spoken_accessory("5 min ago", div().child("5 min ago"))
        .into_any_element()
}

fn section_header(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(px(420.))
        .flex()
        .flex_col()
        .child(SectionHeader::new("story-section-header", "Yesterday"))
        .child(
            ListRow::new("story-section-header-row", "sqrt(144)")
                .subtitle("12")
                .icon(Icon::hero_path("heroicons/clock.svg").list_box()),
        )
        .into_any_element()
}

fn empty_title(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("story-empty-title", "No matches").into_any_element()
}

fn empty_full(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("story-empty-full", "No calculations yet")
        .description("Copied results show up here")
        .icon(Icon::hero_path("heroicons/clock.svg").list_box())
        .into_any_element()
}

fn empty_selected(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("story-empty-selected", "Nothing to show")
        .description("Type to search the history")
        .selected(true)
        .into_any_element()
}
