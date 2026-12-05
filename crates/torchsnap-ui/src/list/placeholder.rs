// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stand-ins for the rows and cells of a long list that the list does not
//! hold yet, drawn in their place while the items are on their way, for
//! example during a fast drag of the scrollbar. A stand-in has the row's
//! or cell's size, so the list keeps its geometry, and nothing moves.
//!
//! Three looks are drawn side by side in the gallery until one is chosen
//! (TODO: keep the chosen look, delete the other two with their stories
//! and references).

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled, Window,
    div, px,
};

use crate::a11y::{Accessible, Role};
use crate::list::ListIcon;
use crate::theme;

/// How a stand-in looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderLook {
    /// Bars where the title and the subtitle will be.
    Skeleton,
    /// The icon's box and a muted ellipsis.
    Ellipsis,
    /// A faint fill and nothing else.
    Tint,
}

/// A stand-in for a row of `height` points.
#[derive(IntoElement)]
pub struct PlaceholderRow {
    id: ElementId,
    look: PlaceholderLook,
    height: f32,
}

impl PlaceholderRow {
    pub fn new(id: impl Into<ElementId>, look: PlaceholderLook, height: f32) -> Self {
        Self {
            id: id.into(),
            look,
            height,
        }
    }
}

impl RenderOnce for PlaceholderRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let bar = |width: f32, height: f32| {
            div()
                .w(gpui::relative(width))
                .h(px(height))
                .rounded(px(3.))
                .bg(palette.text_muted.opacity(0.15))
        };
        // A stand-in is not an option a reader can pick; the field's active
        // option says what is loading.
        let row = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .pl(px(14.))
            .pr(px(20.))
            .h(px(self.height));
        let row = match self.look {
            PlaceholderLook::Skeleton => row.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(8.))
                    .child(bar(0.4, 10.))
                    .child(bar(0.25, 8.)),
            ),
            PlaceholderLook::Ellipsis => row
                .child(
                    div()
                        .flex_none()
                        .size(px(ListIcon::SIZE))
                        .rounded(px(8.))
                        .bg(palette.text_muted.opacity(0.1)),
                )
                .child(div().text_color(palette.text_muted).child("…")),
            PlaceholderLook::Tint => row.bg(palette.text_primary.opacity(0.04)),
        };
        Accessible::new(Role::Group).hidden().apply(row)
    }
}

/// A stand-in for a grid cell of `width` by `height` points.
#[derive(IntoElement)]
pub struct PlaceholderCell {
    id: ElementId,
    look: PlaceholderLook,
    width: f32,
    height: f32,
}

impl PlaceholderCell {
    pub fn new(
        id: impl Into<ElementId>,
        look: PlaceholderLook,
        (width, height): (f32, f32),
    ) -> Self {
        Self {
            id: id.into(),
            look,
            width,
            height,
        }
    }
}

impl RenderOnce for PlaceholderCell {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let cell = div()
            .id(self.id)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(self.width))
            .h(px(self.height));
        let inner = (self.width.min(self.height) * 0.5).max(8.);
        let cell = match self.look {
            PlaceholderLook::Skeleton => cell.child(
                div()
                    .size(px(inner))
                    .rounded(px(6.))
                    .bg(palette.text_muted.opacity(0.15)),
            ),
            PlaceholderLook::Ellipsis => cell.text_color(palette.text_muted).child("…"),
            PlaceholderLook::Tint => cell.child(
                div()
                    .size_full()
                    .rounded(px(6.))
                    .bg(palette.text_primary.opacity(0.04)),
            ),
        };
        Accessible::new(Role::Group).hidden().apply(cell)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext};

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    const LOOKS: [PlaceholderLook; 3] = [
        PlaceholderLook::Skeleton,
        PlaceholderLook::Ellipsis,
        PlaceholderLook::Tint,
    ];

    #[gpui::test]
    fn a_row_stand_in_takes_the_rows_height(cx: &mut TestAppContext) {
        for look in LOOKS {
            for height in [56.0, 76.0, 96.0] {
                let laid = laid_out_height(cx, move || {
                    PlaceholderRow::new("row", look, height).into_any_element()
                });
                assert_eq!(laid, height, "{look:?}");
            }
        }
    }

    #[gpui::test]
    fn a_cell_stand_in_takes_the_cells_box(cx: &mut TestAppContext) {
        for look in LOOKS {
            let (_, cx) = probe(cx, move || {
                div()
                    .flex()
                    .child(
                        div()
                            .debug_selector(|| "cell".into())
                            .child(PlaceholderCell::new("cell", look, (65.6, 49.2))),
                    )
                    .into_any_element()
            });
            let bounds = cx.debug_bounds("cell").expect("laid out");
            assert!(
                (f32::from(bounds.size.width) - 65.6).abs() < 0.5,
                "{look:?}"
            );
            assert!(
                (f32::from(bounds.size.height) - 49.2).abs() < 0.5,
                "{look:?}"
            );
        }
    }
}
