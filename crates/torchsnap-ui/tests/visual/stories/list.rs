// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the launcher's parts around its rows: the search row and
//! the hint bar. The sample texts are demo content, not strings of the
//! product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Window, div};

use super::Story;
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::keys::{Combo, Modifiers, PhysicalKey, key_system};
use torchsnap_ui::layout::{HintBar, HintItem, SearchRow};

pub const STORIES: &[Story] = &[
    Story::new("Search row", "with a trailing hint", search_row).sized(480.0, 80.0),
    Story::new("Hint bar", "one line", hint_bar_short).sized(480.0, 100.0),
    Story::new("Hint bar", "more", hint_bar_more).sized(420.0, 100.0),
    Story::new("Hint bar", "error", hint_bar_error).sized(480.0, 100.0),
    Story::new("Hint bar", "warning", hint_bar_warning).sized(480.0, 100.0),
];

fn search_row(_: &mut Window, _: &mut App) -> AnyElement {
    SearchRow::new(div().child("Safari"))
        .trailing(ShortcutKeys::new(["Esc"]))
        .into_any_element()
}

fn hint(modifiers: Modifiers, key: PhysicalKey, label: &'static str) -> HintItem {
    HintItem::new(Combo::new(modifiers, key), label)
}

/// Cmd on macOS, Ctrl on Linux, as the bar shows the keys of the system
/// they are bound for.
fn standard(cx: &App) -> Modifiers {
    Modifiers::cmd_or_ctrl(key_system(cx))
}

fn hint_bar_short(_: &mut Window, cx: &mut App) -> AnyElement {
    HintBar::new(
        "story-hint-bar-short",
        Some(hint(Modifiers::NONE, PhysicalKey::Enter, "Open")),
        vec![hint(standard(cx), PhysicalKey::Letter('C'), "Copy")],
    )
    .into_any_element()
}

fn hint_bar_more(_: &mut Window, cx: &mut App) -> AnyElement {
    let standard = standard(cx);
    HintBar::new(
        "story-hint-bar-more",
        Some(hint(Modifiers::NONE, PhysicalKey::Enter, "Open Safari")),
        vec![
            hint(standard, PhysicalKey::Letter('C'), "Copy"),
            hint(standard, PhysicalKey::Letter('R'), "Reveal in Finder"),
            hint(standard, PhysicalKey::Comma, "Open settings"),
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
