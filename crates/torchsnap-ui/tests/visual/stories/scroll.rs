// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the scrolling components.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use torchsnap_ui::scroll::{ScrollView, VirtualList};
use torchsnap_ui::theme;

pub const STORIES: &[Story] = &[
    Story::new("Scroll view", "overflowing", scroll_view).sized(320.0, 160.0),
    Story::new("Virtual list", "uniform rows", virtual_list).sized(320.0, 160.0),
    Story::new("Virtual list", "variable rows", virtual_list_variable).sized(320.0, 160.0),
    Story::new("Code view", "unwrapped", code_view_unwrapped).sized(320.0, 160.0),
    Story::new("Code view", "wrapped", code_view_wrapped).sized(320.0, 160.0),
];

fn row_label(index: usize, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    div()
        .h(px(24.))
        .px(px(8.))
        .flex()
        .items_center()
        .text_color(palette.text_primary)
        .child(format!("Row {index}"))
        .into_any_element()
}

/// Thirty rows in a box of 128 points, so the content overflows and the
/// scrollbar has a track.
fn scroll_view(_: &mut Window, cx: &mut App) -> AnyElement {
    let rows = (0..30).map(|index| row_label(index, cx));
    div()
        .h(px(128.))
        .child(
            ScrollView::new("story-scroll-view")
                .size_full()
                .children(rows),
        )
        .into_any_element()
}

fn virtual_list(window: &mut Window, cx: &mut App) -> AnyElement {
    let list = window.use_keyed_state("story-virtual-list", cx, |_, _| {
        VirtualList::uniform("story-virtual-list-rows", 1000, |index, _, cx| {
            row_label(index, cx)
        })
    });
    div().h(px(128.)).child(list).into_any_element()
}

/// A row of 24, 40 or 56 points, with a rule under it so the heights show.
fn variable_row(index: usize, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let height = [24., 40., 56.][index % 3];
    div()
        .w_full()
        .h(px(height))
        .px(px(8.))
        .flex()
        .items_center()
        .border_b_1()
        .border_color(palette.border)
        .text_color(palette.text_primary)
        .child(format!("Row {index}"))
        .into_any_element()
}

/// Rows of unequal height: the scrollbar thumb is sized from the
/// estimate until the rows are measured.
fn virtual_list_variable(window: &mut Window, cx: &mut App) -> AnyElement {
    let list = window.use_keyed_state("story-virtual-list-variable", cx, |_, _| {
        VirtualList::variable(
            "story-virtual-list-variable-rows",
            1000,
            px(40.),
            |index, _, cx| variable_row(index, cx),
        )
    });
    div().h(px(128.)).child(list).into_any_element()
}

/// A snippet with one line wider than the pane.
const CODE_SAMPLE: &str = "fn main() {\n    let greeting = \"a line that is longer than the pane is wide, to show the cut\";\n    show(greeting);\n}";

fn code_view_unwrapped(window: &mut Window, cx: &mut App) -> AnyElement {
    let list = window.use_keyed_state("story-code-unwrapped", cx, |_, _| {
        torchsnap_ui::text::code_view::code_list("story-code-unwrapped-rows", CODE_SAMPLE, false)
    });
    div()
        .h(px(128.))
        .child(torchsnap_ui::text::code_view::CodeView::new(list, cx))
        .into_any_element()
}

fn code_view_wrapped(window: &mut Window, cx: &mut App) -> AnyElement {
    let list = window.use_keyed_state("story-code-wrapped", cx, |_, _| {
        torchsnap_ui::text::code_view::code_list("story-code-wrapped-rows", CODE_SAMPLE, true)
    });
    div()
        .h(px(128.))
        .child(torchsnap_ui::text::code_view::CodeView::new(list, cx))
        .into_any_element()
}
