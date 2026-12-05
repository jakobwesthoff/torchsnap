// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stand-ins for the rows and cells of a long list that the list does not
//! hold yet, drawn in their place while the items are on their way, for
//! example during a fast drag of the scrollbar. A stand-in has the row's
//! or cell's size, so the list keeps its geometry, and nothing moves. A row
//! shows a skeleton of the icon box, the title and the subtitle; a cell a
//! skeleton of its picture.

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled, Window,
    div, prelude::FluentBuilder as _, px,
};

use crate::a11y::{Accessible, Role};
use crate::list::ListIcon;
use crate::theme;

/// How strongly a skeleton's shapes show against the surface.
const SKELETON_OPACITY: f32 = 0.15;

/// A stand-in for a row of `height` points.
#[derive(IntoElement)]
pub struct PlaceholderRow {
    id: ElementId,
    height: f32,
    blank: bool,
    selected: bool,
}

impl PlaceholderRow {
    pub fn new(id: impl Into<ElementId>, height: f32) -> Self {
        Self {
            id: id.into(),
            height,
            blank: false,
            selected: false,
        }
    }

    /// Keeps the row's room without the skeleton's shapes, for the moment
    /// before a stand-in is due.
    #[must_use]
    pub fn blank(mut self, blank: bool) -> Self {
        self.blank = blank;
        self
    }

    /// Draws the selection as `ListRow` does, for a selected place whose
    /// item has not arrived.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for PlaceholderRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let shape = palette.text_muted.opacity(SKELETON_OPACITY);
        let bar = |width: f32, height: f32| {
            div()
                .w(gpui::relative(width))
                .h(px(height))
                .rounded(px(3.))
                .bg(shape)
        };
        // Every row of a list has an icon box, so the skeleton has one in
        // the same place as `ListRow` draws it, behind the same padding and
        // selection border.
        let row = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .pl(px(12.))
            .pr(px(20.))
            .h(px(self.height))
            .border_l(px(2.))
            .border_color(if self.selected {
                palette.accent
            } else {
                gpui::transparent_black()
            })
            .when(self.selected, |row| row.bg(palette.selection))
            .when(!self.blank, |row| {
                row.child(
                    div()
                        .flex_none()
                        .size(px(ListIcon::SIZE))
                        .rounded(px(8.))
                        .bg(shape),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(8.))
                        .child(bar(0.4, 10.))
                        .child(bar(0.25, 8.)),
                )
            });
        // A stand-in is not an option a reader can pick; the field's active
        // option says what is loading.
        Accessible::new(Role::Group).hidden().apply(row)
    }
}

/// A stand-in for a grid cell of `width` by `height` points.
#[derive(IntoElement)]
pub struct PlaceholderCell {
    id: ElementId,
    width: f32,
    height: f32,
}

impl PlaceholderCell {
    pub fn new(id: impl Into<ElementId>, (width, height): (f32, f32)) -> Self {
        Self {
            id: id.into(),
            width,
            height,
        }
    }
}

impl RenderOnce for PlaceholderCell {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let shape = theme::palette(cx).text_muted.opacity(SKELETON_OPACITY);
        let inner = (self.width.min(self.height) * 0.5).max(8.);
        let cell = div()
            .id(self.id)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(self.width))
            .h(px(self.height))
            .child(div().size(px(inner)).rounded(px(6.)).bg(shape));
        Accessible::new(Role::Group).hidden().apply(cell)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext};

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    #[gpui::test]
    fn a_row_stand_in_takes_the_rows_height(cx: &mut TestAppContext) {
        for height in [56.0, 76.0, 96.0] {
            let laid = laid_out_height(cx, move || {
                PlaceholderRow::new("row", height).into_any_element()
            });
            assert_eq!(laid, height);
        }
    }

    #[gpui::test]
    fn a_cell_stand_in_takes_the_cells_box(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, move || {
            div()
                .flex()
                .child(
                    div()
                        .debug_selector(|| "cell".into())
                        .child(PlaceholderCell::new("cell", (65.6, 49.2))),
                )
                .into_any_element()
        });
        let bounds = cx.debug_bounds("cell").expect("laid out");
        assert!((f32::from(bounds.size.width) - 65.6).abs() < 0.5);
        assert!((f32::from(bounds.size.height) - 49.2).abs() < 0.5);
    }
}
