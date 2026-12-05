// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the result list parts. The sample texts are demo content,
//! not strings of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};
use torchsnap_ui::icon::Icon;

use super::Story;
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::keys::{Combo, Modifiers};
use torchsnap_ui::layout::{HintBar, HintItem, SearchRow};
use torchsnap_ui::list::{
    GridCaption, GridCell, GridRow, ItemGrid, ListRow, PlaceholderCell, PlaceholderRow, RowHeight,
    SectionHeader,
};
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("List row", "title only", row_title).sized(420.0, 80.0),
    Story::new("List row", "subtitle and matches", row_matches).sized(420.0, 80.0),
    Story::new("List row", "selected", row_selected).sized(420.0, 80.0),
    Story::new("List row", "double height", row_double).sized(420.0, 100.0),
    Story::new("List row", "muted title", row_muted_title).sized(420.0, 80.0),
    Story::new("List icon", "kinds", icon_kinds).sized(320.0, 80.0),
    Story::new("Search row", "with a trailing hint", search_row).sized(480.0, 80.0),
    Story::new("Hint bar", "one line", hint_bar_short).sized(480.0, 100.0),
    Story::new("Hint bar", "wrapped", hint_bar_wrapped).sized(420.0, 120.0),
    Story::new("Hint bar", "error", hint_bar_error).sized(480.0, 100.0),
    Story::new("Hint bar", "warning", hint_bar_warning).sized(480.0, 100.0),
    Story::new("Item grid", "emoji with caption", item_grid).sized(680.0, 220.0),
    Story::new("Placeholder", "rows", placeholder_rows).sized(420.0, 200.0),
    Story::new("Placeholder", "cells", placeholder_cells).sized(420.0, 120.0),
];

fn row_title(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-title", "Calculator")
        .icon(Icon::fallback().list_box())
        .into_any_element()
}

fn row_matches(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-matches", "Safari")
        .title_matches(vec![0, 1])
        .subtitle("/Applications/Safari.app")
        .subtitle_matches(vec![14, 15, 16])
        .icon(Icon::hero_path("heroicons/globe-alt.svg").list_box())
        .into_any_element()
}

fn row_selected(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-selected", "Calendar")
        .subtitle("Plans the week")
        .selected(true)
        .icon(Icon::emoji("📅").list_box())
        .into_any_element()
}

fn row_double(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-double", "Meeting notes")
        .subtitle("Agenda for Thursday: the launcher views, the grid of emoji and what the detail pane shows")
        .height(RowHeight::Double)
        .icon(Icon::emoji("📝").list_box())
        .into_any_element()
}

/// A row whose item has no title of its own, under a word that stands in
/// for it.
fn row_muted_title(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-muted-title", "Untitled")
        .muted_title(true)
        .subtitle("Added today")
        .icon(Icon::fallback().list_box())
        .into_any_element()
}

fn search_row(_: &mut Window, _: &mut App) -> AnyElement {
    SearchRow::new(div().child("Safari"))
        .trailing(ShortcutKeys::new(["Esc"]))
        .into_any_element()
}

fn hint(modifiers: Modifiers, key: &str, label: &'static str) -> HintItem {
    HintItem::new(Combo::new(modifiers, key), label)
}

fn hint_bar_short(_: &mut Window, _: &mut App) -> AnyElement {
    HintBar::new(
        "story-hint-bar-short",
        Some(hint(Modifiers::NONE, "Enter", "Open")),
        vec![hint(Modifiers::COMMAND, "C", "Copy")],
    )
    .into_any_element()
}

fn hint_bar_wrapped(_: &mut Window, _: &mut App) -> AnyElement {
    HintBar::new(
        "story-hint-bar-wrapped",
        Some(hint(Modifiers::NONE, "Enter", "Open Safari")),
        vec![
            hint(Modifiers::COMMAND, "C", "Copy"),
            hint(Modifiers::COMMAND, "R", "Reveal in Finder"),
            hint(Modifiers::COMMAND, "Comma", "Open settings"),
        ],
    )
    .into_any_element()
}

fn hint_bar_error(_: &mut Window, _: &mut App) -> AnyElement {
    HintBar::error(
        "story-hint-bar-error",
        "Safari failed: no such file or directory",
    )
    .into_any_element()
}

fn hint_bar_warning(_: &mut Window, _: &mut App) -> AnyElement {
    HintBar::warning("story-hint-bar-warning", "Changed, press again").into_any_element()
}

fn icon_kinds(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(px(12.))
        .child(Icon::hero_path("heroicons/power.svg").list_box())
        .child(Icon::fallback().list_box())
        .child(Icon::emoji("🧮").list_box())
        .child(Icon::pending().list_box())
        .into_any_element()
}

/// Ten small square cells per row at the launcher's 656 points, the
/// second cell selected, under a section header.
fn item_grid(_: &mut Window, _: &mut App) -> AnyElement {
    const EMOJI: [&str; 14] = [
        "🦀", "🐙", "🦊", "🐝", "🌵", "🍋", "🎈", "🚲", "⚓", "🧭", "🎻", "🪁", "🧩", "🍄",
    ];
    let cell_side = 656.0 / 10.0;
    let cell = |index: usize| {
        GridCell::new(
            index,
            (index / 10 + 1, index % 10 + 1),
            "emoji",
            div().text_size(px(28.)).child(EMOJI[index]),
        )
        .selected(index == 1)
    };
    let header = SectionHeader::new("story-grid-section", "Animals and nature");
    div()
        .px(px(12.))
        .flex()
        .flex_col()
        .child(
            ItemGrid::new("story-grid", "Emoji", EMOJI.len(), (cell_side, cell_side)).rows([
                GridRow::Header(header.into_any_element()),
                GridRow::Cells((0..10).map(cell).collect()),
                GridRow::Cells((10..EMOJI.len()).map(cell).collect()),
            ]),
        )
        .child(
            GridCaption::new(":octopus:")
                .title_matches(vec![1, 2, 3])
                .subtitle("octopus")
                .subtitle_matches(vec![0, 1, 2]),
        )
        .into_any_element()
}

/// A real row above stand-ins of single and double height, as a list shows
/// them while a fast scroll waits for its items.
fn placeholder_rows(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(
            ListRow::new("story-placeholder-real", "Calendar").icon(Icon::emoji("📅").list_box()),
        )
        .child(PlaceholderRow::new("story-placeholder-single", 56.0))
        .child(PlaceholderRow::new("story-placeholder-double", 76.0))
        .into_any_element()
}

/// Stand-in cells of a small square grid beside two real ones.
fn placeholder_cells(_: &mut Window, _: &mut App) -> AnyElement {
    let side = 65.6;
    div()
        .flex()
        .child(
            div()
                .w(px(side))
                .h(px(side))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(28.))
                .child("🦀"),
        )
        .child(
            div()
                .w(px(side))
                .h(px(side))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(28.))
                .child("🐙"),
        )
        .children((0..4).map(|index| {
            PlaceholderCell::new(
                gpui::ElementId::named_usize("story-placeholder-cell", index),
                (side, side),
            )
        }))
        .into_any_element()
}
