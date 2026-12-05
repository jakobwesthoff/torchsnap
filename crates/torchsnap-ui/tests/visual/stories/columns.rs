// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the column header, laid out like the developer console's.

use gpui::{AnyElement, App, Entity, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use torchsnap_ui::assets::MONO_FONT_FAMILY;
use torchsnap_ui::scroll::{ColumnHeader, ColumnInsets, ColumnLayout, ColumnSpec, Resize};
use torchsnap_ui::theme;

pub const STORIES: &[Story] = &[
    Story::new("Column header", "console columns", header).sized(480.0, 32.0),
    Story::new("Column header", "source dragged wider", header_dragged).sized(480.0, 32.0),
];

const INSETS: ColumnInsets = ColumnInsets {
    leading: px(12.),
    gap: px(8.),
};

/// The console's five columns with content widths of its sample rows: the
/// time, level and host columns are fixed, the source column can be
/// dragged and the message fills the rest. The source column keeps room
/// for the dot its rows draw before each name, so its title starts over
/// the names.
fn layout(window: &mut Window, cx: &mut App, id: &'static str) -> Entity<ColumnLayout> {
    window.use_keyed_state(id, cx, |_, _| {
        let mut layout = ColumnLayout::new([
            ColumnSpec::new("time", "Time", Resize::Fixed),
            ColumnSpec::new("level", "Level", Resize::Fixed),
            ColumnSpec::new("source", "Source", Resize::Drag).lead(px(14.)),
            ColumnSpec::new("host", "", Resize::Fixed),
            ColumnSpec::new("message", "Message", Resize::Fill),
        ]);
        layout.set_fits(&[
            ("time", px(80.)),
            ("level", px(40.)),
            ("source", px(66.)),
            ("host", px(28.)),
        ]);
        layout
    })
}

fn framed(layout: Entity<ColumnLayout>, cx: &App) -> AnyElement {
    let metrics = theme::Theme::of(cx).metrics;
    div()
        .font_family(MONO_FONT_FAMILY)
        .text_size(metrics.text_sm.size)
        .child(ColumnHeader::new(layout, INSETS))
        .into_any_element()
}

fn header(window: &mut Window, cx: &mut App) -> AnyElement {
    let layout = layout(window, cx, "story-column-header");
    framed(layout, cx)
}

/// The state after a drag of the source handle 40 points to the right.
fn header_dragged(window: &mut Window, cx: &mut App) -> AnyElement {
    let layout = layout(window, cx, "story-column-header-dragged");
    layout.update(cx, |layout, _| {
        if !layout.is_dragged("source") {
            layout.begin_drag("source", px(0.));
            layout.drag_to(px(40.), 2.0);
        }
    });
    framed(layout, cx)
}
