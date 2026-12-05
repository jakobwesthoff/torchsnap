// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the launcher's parts around its rows: the search row and
//! the hint bar. The sample texts are demo content, not strings of the
//! product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Window, div};

use super::Story;
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::keys::{Combo, Modifiers};
use torchsnap_ui::layout::{HintBar, HintItem, SearchRow};

pub const STORIES: &[Story] = &[
    Story::new("Search row", "with a trailing hint", search_row).sized(480.0, 80.0),
    Story::new("Hint bar", "one line", hint_bar_short).sized(480.0, 100.0),
    Story::new("Hint bar", "wrapped", hint_bar_wrapped).sized(420.0, 120.0),
    Story::new("Hint bar", "error", hint_bar_error).sized(480.0, 100.0),
    Story::new("Hint bar", "warning", hint_bar_warning).sized(480.0, 100.0),
];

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
