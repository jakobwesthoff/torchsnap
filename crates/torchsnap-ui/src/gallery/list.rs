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
use crate::list::{ListIcon, ListRow};
use crate::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("List row", "title only", row_title).sized(420.0, 80.0),
    Story::new("List row", "subtitle and matches", row_matches).sized(420.0, 80.0),
    Story::new("List row", "selected", row_selected).sized(420.0, 80.0),
    Story::new("List icon", "kinds", icon_kinds).sized(320.0, 80.0),
    Story::new("Search row", "with a trailing hint", search_row).sized(480.0, 80.0),
    Story::new("Hint bar", "one line", hint_bar_short).sized(480.0, 100.0),
    Story::new("Hint bar", "wrapped", hint_bar_wrapped).sized(420.0, 120.0),
    Story::new("Hint bar", "error", hint_bar_error).sized(480.0, 100.0),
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
