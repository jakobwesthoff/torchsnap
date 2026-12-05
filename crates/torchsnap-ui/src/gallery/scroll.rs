// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the scrolling components.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use crate::scroll::{ScrollView, VirtualList};
use crate::theme;

pub const STORIES: &[Story] = &[
    Story::new("Scroll view", "overflowing", scroll_view).sized(320.0, 160.0),
    Story::new("Virtual list", "uniform rows", virtual_list).sized(320.0, 160.0),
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
        .child(ScrollView::new("story-scroll-view").children(rows))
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
