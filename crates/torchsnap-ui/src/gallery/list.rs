// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the result list parts. The sample texts are demo content,
//! not strings of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use crate::controls::ShortcutKeys;
use crate::keys::{Combo, Modifiers};
use crate::layout::{HintBar, HintItem, SearchRow};
use crate::list::{
    GridCaption, GridCell, GridRow, ItemGrid, ListIcon, ListRow, PlaceholderCell, PlaceholderLook,
    PlaceholderRow, RowHeight, SectionHeader,
};
use crate::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("List row", "title only", row_title).sized(420.0, 80.0),
    Story::new("List row", "subtitle and matches", row_matches).sized(420.0, 80.0),
    Story::new("List row", "selected", row_selected).sized(420.0, 80.0),
    Story::new("List row", "double height", row_double).sized(420.0, 100.0),
    Story::new("List icon", "kinds", icon_kinds).sized(320.0, 80.0),
    Story::new("Search row", "with a trailing hint", search_row).sized(480.0, 80.0),
    Story::new("Hint bar", "one line", hint_bar_short).sized(480.0, 100.0),
    Story::new("Hint bar", "wrapped", hint_bar_wrapped).sized(420.0, 120.0),
    Story::new("Hint bar", "error", hint_bar_error).sized(480.0, 100.0),
    Story::new("Hint bar", "warning", hint_bar_warning).sized(480.0, 100.0),
    Story::new("Item grid", "emoji with caption", item_grid).sized(680.0, 220.0),
    Story::new("Placeholder", "rows skeleton", placeholder_rows_skeleton).sized(420.0, 200.0),
    Story::new("Placeholder", "rows ellipsis", placeholder_rows_ellipsis).sized(420.0, 200.0),
    Story::new("Placeholder", "rows tint", placeholder_rows_tint).sized(420.0, 200.0),
    Story::new("Placeholder", "cells skeleton", placeholder_cells_skeleton).sized(420.0, 120.0),
    Story::new("Placeholder", "cells ellipsis", placeholder_cells_ellipsis).sized(420.0, 120.0),
    Story::new("Placeholder", "cells tint", placeholder_cells_tint).sized(420.0, 120.0),
];

fn row_title(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-title", "Calculator")
        .icon(ListIcon::fallback())
        .into_any_element()
}

fn row_matches(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-matches", "Safari")
        .title_matches(vec![0, 1])
        .subtitle("/Applications/Safari.app")
        .subtitle_matches(vec![14, 15, 16])
        .icon(ListIcon::hero("heroicons/globe-alt.svg"))
        .into_any_element()
}

fn row_selected(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-selected", "Calendar")
        .subtitle("Plans the week")
        .selected(true)
        .icon(ListIcon::emoji("📅"))
        .into_any_element()
}

fn row_double(_: &mut Window, _: &mut App) -> AnyElement {
    ListRow::new("story-row-double", "Meeting notes")
        .subtitle("Agenda for Thursday: the launcher views, the grid of emoji and what the detail pane shows")
        .height(RowHeight::Double)
        .icon(ListIcon::emoji("📝"))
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
        .child(ListIcon::hero("heroicons/power.svg"))
        .child(ListIcon::fallback())
        .child(ListIcon::emoji("🧮"))
        .child(ListIcon::pending())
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

/// Three stand-in rows, single, double and triple height, between real
/// rows, as a list shows them while a fast scroll waits for its items.
fn placeholder_rows(look: PlaceholderLook) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(ListRow::new("story-placeholder-real", "Calendar").icon(ListIcon::emoji("📅")))
        .child(PlaceholderRow::new("story-placeholder-single", look, 56.0))
        .child(PlaceholderRow::new("story-placeholder-double", look, 76.0))
        .into_any_element()
}

fn placeholder_rows_skeleton(_: &mut Window, _: &mut App) -> AnyElement {
    placeholder_rows(PlaceholderLook::Skeleton)
}

fn placeholder_rows_ellipsis(_: &mut Window, _: &mut App) -> AnyElement {
    placeholder_rows(PlaceholderLook::Ellipsis)
}

fn placeholder_rows_tint(_: &mut Window, _: &mut App) -> AnyElement {
    placeholder_rows(PlaceholderLook::Tint)
}

/// Stand-in cells of a small square grid beside two real ones.
fn placeholder_cells(look: PlaceholderLook) -> AnyElement {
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
                look,
                (side, side),
            )
        }))
        .into_any_element()
}

fn placeholder_cells_skeleton(_: &mut Window, _: &mut App) -> AnyElement {
    placeholder_cells(PlaceholderLook::Skeleton)
}

fn placeholder_cells_ellipsis(_: &mut Window, _: &mut App) -> AnyElement {
    placeholder_cells(PlaceholderLook::Ellipsis)
}

fn placeholder_cells_tint(_: &mut Window, _: &mut App) -> AnyElement {
    placeholder_cells(PlaceholderLook::Tint)
}
