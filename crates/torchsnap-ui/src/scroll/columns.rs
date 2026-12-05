// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Columns for the rows of a [`VirtualList`](super::VirtualList): their
//! widths, a header that names them and lets the user drag a column's edge.
//!
//! A virtual list lays out each row on its own, so rows cannot share a flex
//! width. The owner of the list measures what each column needs with
//! [`widest`], hands the widths to a [`ColumnLayout`], and builds every row
//! cell through [`ColumnLayout::cell`], so a width that changes changes all
//! rows at once. The owner calls
//! [`VirtualList::rows_changed`](super::VirtualList::rows_changed) when
//! [`ColumnLayout::revision`] moves, because the width of the column that
//! takes the rest changes with the others.
//!
//! The drag handle follows the pattern of `gpui-component` 0.8.1
//! (`table/state.rs`, Apache-2.0, see `THIRD-PARTY-NOTICES`): a handle that
//! starts a GPUI drag with an empty drag view, a drag-move listener that
//! reads the pointer, and a double click that fits the column.

use crate::flex::h_flex;
use gpui::{
    App, AppContext as _, Div, ElementId, Empty, Entity, EntityId, Font, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Render, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Text, TextRun, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::theme;

// =========================================================
// Widths
// =========================================================

/// How a column gets its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resize {
    /// The width of the content. The user cannot change it.
    Fixed,
    /// The width of the content until the user drags the column's right
    /// edge.
    Drag,
    /// Whatever is left of the row. At most one column per layout, with no
    /// width of its own and no handle.
    Fill,
}

/// One column: the id the owner names it by, the title its header shows
/// and how it gets its width.
#[derive(Debug, Clone)]
pub struct ColumnSpec {
    pub id: &'static str,
    pub title: SharedString,
    pub resize: Resize,
    /// The room at the start of the cells that the rows fill with something
    /// other than text, such as a dot before a name. The header's title
    /// starts after it, so the title stands over the text of the rows.
    pub lead: Pixels,
}

impl ColumnSpec {
    pub fn new(id: &'static str, title: impl Into<SharedString>, resize: Resize) -> Self {
        Self {
            id,
            title: title.into(),
            resize,
            lead: px(0.),
        }
    }

    /// Reserves `lead` at the start of the column's cells, on top of the
    /// content width the owner sets.
    #[must_use]
    pub fn lead(mut self, lead: Pixels) -> Self {
        self.lead = lead;
        self
    }
}

struct Column {
    spec: ColumnSpec,
    /// The width the content needs, set by the owner.
    fit: Pixels,
    min: Pixels,
    max: Pixels,
    /// The width the user dragged the column to.
    dragged: Option<Pixels>,
}

impl Column {
    /// The dragged width, else the content's and the lead, kept inside the
    /// limits. A dragged width is the whole cell, so the lead is not added
    /// to it. A minimum above the maximum wins, so the limits cannot panic.
    fn width(&self) -> Pixels {
        self.dragged
            .unwrap_or(self.fit + self.spec.lead)
            .min(self.max)
            .max(self.min)
    }
}

/// A drag in progress: where the pointer went down and how wide the column
/// was then, so a move needs no cell bounds.
#[derive(Clone, Copy)]
struct Drag {
    id: &'static str,
    start_x: Pixels,
    start_width: Pixels,
}

/// The widths of the columns of one list. The owner keeps it in an
/// `Entity`, sets the content widths and limits on every render and reads
/// the widths when it builds a row.
pub struct ColumnLayout {
    columns: Vec<Column>,
    drag: Option<Drag>,
    /// The widths as of the last change, to tell whether a call changed
    /// any.
    settled: Vec<Pixels>,
    revision: u64,
}

impl ColumnLayout {
    /// Columns in the order of `specs`. At most one is [`Resize::Fill`].
    pub fn new(specs: impl IntoIterator<Item = ColumnSpec>) -> Self {
        let columns: Vec<Column> = specs
            .into_iter()
            .map(|spec| Column {
                spec,
                fit: px(0.),
                min: px(0.),
                max: Pixels::MAX,
                dragged: None,
            })
            .collect();
        assert!(
            columns
                .iter()
                .filter(|column| column.spec.resize == Resize::Fill)
                .count()
                <= 1,
            "a layout has at most one column that fills the row"
        );
        let mut layout = Self {
            columns,
            drag: None,
            settled: Vec::new(),
            revision: 0,
        };
        layout.settled = layout.widths();
        layout
    }

    fn column_mut(&mut self, id: &str) -> &mut Column {
        self.columns
            .iter_mut()
            .find(|column| column.spec.id == id)
            .unwrap_or_else(|| panic!("the layout has no column {id:?}"))
    }

    fn widths(&self) -> Vec<Pixels> {
        self.columns.iter().map(Column::width).collect()
    }

    /// Bumps the revision when a width differs from the last call's.
    fn settle(&mut self) {
        let widths = self.widths();
        if widths != self.settled {
            self.settled = widths;
            self.revision += 1;
        }
    }

    /// Sets the content width of the columns named. A column that fills
    /// the row has none.
    pub fn set_fits(&mut self, fits: &[(&str, Pixels)]) {
        for (id, fit) in fits {
            let column = self.column_mut(id);
            assert!(
                column.spec.resize != Resize::Fill,
                "the column {id:?} fills the row and has no content width"
            );
            column.fit = *fit;
        }
        self.settle();
    }

    /// Sets the smallest and the largest width of a column, for a dragged
    /// width as much as a content width.
    pub fn set_limits(&mut self, id: &str, min: Pixels, max: Pixels) {
        let column = self.column_mut(id);
        column.min = min;
        column.max = max;
        self.settle();
    }

    /// The width of a column, `None` for the one that fills the row.
    pub fn width(&self, id: &str) -> Option<Pixels> {
        self.columns
            .iter()
            .find(|column| column.spec.id == id)
            .filter(|column| column.spec.resize != Resize::Fill)
            .map(Column::width)
    }

    /// The room the column's cells keep free at their start.
    pub fn lead(&self, id: &str) -> Pixels {
        self.columns
            .iter()
            .find(|column| column.spec.id == id)
            .unwrap_or_else(|| panic!("the layout has no column {id:?}"))
            .spec
            .lead
    }

    /// Whether the user dragged the column away from its content width.
    pub fn is_dragged(&self, id: &str) -> bool {
        self.columns
            .iter()
            .any(|column| column.spec.id == id && column.dragged.is_some())
    }

    /// Moves whenever the width of any column changes: through the content,
    /// the limits or the user. A call that leaves every width as it was
    /// leaves the revision alone, so the owner can set fits and limits on
    /// every render.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The columns in order, with the width of each.
    pub fn columns(&self) -> impl Iterator<Item = (&ColumnSpec, Option<Pixels>)> {
        self.columns.iter().map(|column| {
            let width = (column.spec.resize != Resize::Fill).then(|| column.width());
            (&column.spec, width)
        })
    }

    /// A cell of the column `id`: the width of the column and no shrinking.
    /// Rows put each cell's content into it. The column that fills the row
    /// takes a `flex_1` element of the row's own.
    pub fn cell(&self, id: &str) -> Div {
        let width = self
            .width(id)
            .unwrap_or_else(|| panic!("the column {id:?} has no width of its own"));
        div().flex_none().w(width)
    }

    // ---- dragging ----

    /// The pointer went down on the handle of column `id` at `pointer_x`.
    /// Only a column that can be dragged starts a drag.
    pub fn begin_drag(&mut self, id: &'static str, pointer_x: Pixels) {
        let column = self.column_mut(id);
        if column.spec.resize != Resize::Drag {
            return;
        }
        let start_width = column.width();
        self.drag = Some(Drag {
            id,
            start_x: pointer_x,
            start_width,
        });
    }

    /// The pointer moved to `pointer_x` with the button down. The column
    /// follows by the distance moved since the pointer went down, in whole
    /// device pixels at `scale_factor`, so a trackpad's fractions do not
    /// change a width. Without a drag, nothing happens: a drag that GPUI
    /// starts after a double click finds none.
    pub fn drag_to(&mut self, pointer_x: Pixels, scale_factor: f32) {
        let Some(Drag {
            id,
            start_x,
            start_width,
        }) = self.drag
        else {
            return;
        };
        let wanted = start_width + (pointer_x - start_x);
        let snapped = px((f32::from(wanted) * scale_factor).round() / scale_factor);
        self.column_mut(id).dragged = Some(snapped);
        self.settle();
    }

    /// Returns the column to the width of its content and ends a drag in
    /// progress, so that the pointer's next moves do not undo it.
    pub fn fit(&mut self, id: &str) {
        self.column_mut(id).dragged = None;
        self.drag = None;
        self.settle();
    }
}

// =========================================================
// Measuring
// =========================================================

/// The width of `width` rounded up to whole device pixels. GPUI rounds the
/// width it is given to the nearest device pixel but rounds text up, so a
/// cell sized from a raw measurement can be a device pixel narrower than its
/// text and cut it off.
pub fn ceil_to_device(width: Pixels, scale_factor: f32) -> Pixels {
    let mut device_pixels = (f32::from(width) * scale_factor).ceil();
    // Dividing back can land one ulp below the width at a fractional scale,
    // and the text is cut for that ulp too.
    if px(device_pixels / scale_factor) < width {
        device_pixels += 1.0;
    }
    px(device_pixels / scale_factor)
}

/// The width of the widest of `texts` in `font` at `size`, ready to size a
/// cell with: rounded up to whole device pixels. Nothing to measure gives
/// zero.
pub fn widest(window: &Window, font: &Font, size: Pixels, texts: &[SharedString]) -> Pixels {
    let text_system = window.text_system();
    let widest = texts
        .iter()
        .map(|text| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            text_system.layout_line(text, size, &[run], None).width
        })
        .fold(px(0.), Pixels::max);
    ceil_to_device(widest, window.scale_factor())
}

// =========================================================
// The header
// =========================================================

/// Where the cells of a row start and how far apart they are. The header
/// and the rows take the same value, so their cells line up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnInsets {
    /// Everything left of the first cell: a stripe, the padding.
    pub leading: Pixels,
    /// The space between two cells.
    pub gap: Pixels,
}

/// The width of the area on a column's right edge that starts a drag.
const HANDLE_WIDTH: f32 = 8.0;

/// What a drag of a handle carries: the layout it belongs to, so two
/// headers in one window do not move each other's columns (GPUI calls every
/// drag-move listener for every drag of its type).
#[derive(Clone)]
struct ColumnDrag {
    layout: EntityId,
}

impl Render for ColumnDrag {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The row of titles over a list's columns, with a handle on the right
/// edge of each [`Resize::Drag`] column. Dragging the handle changes the
/// column's width, a double click fits it to its content.
///
/// The handles take no focus, and pressing one leaves the focus where it
/// was. They are hidden from assistive technology: the pointer action has a
/// keyboard counterpart in [`ColumnLayout::fit`], which the owner binds to a
/// key. The header is one group named "Column headers", and each title in
/// it is a text node keyed by the header and the column.
#[derive(IntoElement)]
pub struct ColumnHeader {
    layout: Entity<ColumnLayout>,
    insets: ColumnInsets,
}

impl ColumnHeader {
    pub fn new(layout: Entity<ColumnLayout>, insets: ColumnInsets) -> Self {
        Self { layout, insets }
    }
}

/// The title of the column `column` in the header of `layout`. Headers of
/// several lists in one window have columns of the same name, so the
/// layout's entity makes the id unique.
fn title_text(layout: EntityId, column: &'static str, title: SharedString) -> Text {
    a11y_text::text(
        &ElementId::from(("column-header", layout.as_u64())),
        column,
        title,
    )
}

impl RenderOnce for ColumnHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let layout_id = self.layout.entity_id();
        let insets = self.insets;

        let cells: Vec<_> = self
            .layout
            .read(cx)
            .columns()
            .map(|(spec, width)| (spec.id, spec.title.clone(), spec.resize, spec.lead, width))
            .collect();

        let mut row = Accessible::labelled(Role::Group, "Column headers")
            .apply(div().id(("column-header", layout_id.as_u64())))
            .debug_selector(|| "column-header".into())
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .gap(insets.gap)
            .pl(insets.leading)
            .text_color(palette.text_muted);

        for (id, title, resize, lead, width) in cells {
            let mut cell = h_flex().items_center().relative();
            cell = match width {
                Some(width) => cell.flex_none().w(width),
                None => cell.flex_1().min_w_0(),
            };
            // The lead is the room the rows keep for a dot or an icon, so the
            // title starts where their text does.
            let label = div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .pl(lead)
                .child(
                    div()
                        .debug_selector(move || format!("column-title-{id}"))
                        .child(title_text(layout_id, id, title)),
                );
            cell = cell.child(label);
            if resize == Resize::Drag {
                cell = cell.child(self.handle(id, insets.gap, &palette));
            }
            row = row.child(cell);
        }

        let layout = self.layout.clone();
        row.on_drag_move::<ColumnDrag>(move |event, window, cx| {
            let drag = event.drag(cx);
            if drag.layout != layout_id {
                return;
            }
            let x = event.event.position.x;
            let scale = window.scale_factor();
            layout.update(cx, |layout, cx| {
                let revision = layout.revision();
                layout.drag_to(x, scale);
                if layout.revision() != revision {
                    cx.notify();
                }
            });
        })
    }
}

impl ColumnHeader {
    /// The handle on the right edge of column `id`, straddling the gap to
    /// the next column.
    fn handle(&self, id: &'static str, gap: Pixels, palette: &theme::Colors) -> impl IntoElement {
        let layout = self.layout.clone();
        let layout_id = layout.entity_id();
        let hairline = palette.border;
        let hairline_hover = palette.text_muted;
        Accessible::new(Role::Group)
            .hidden()
            .apply(div().id(ElementId::Name(
                format!("column-handle-{id}-{}", layout_id.as_u64()).into(),
            )))
            .debug_selector(move || format!("column-handle-{id}"))
            .absolute()
            .top_0()
            .bottom_0()
            .right(-(gap / 2.0 + px(HANDLE_WIDTH / 2.0)))
            .w(px(HANDLE_WIDTH))
            .flex()
            .justify_center()
            .cursor_col_resize()
            .child(
                div()
                    .w(px(1.))
                    .h_full()
                    .bg(hairline)
                    .hover(move |style| style.bg(hairline_hover)),
            )
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                // A press on a focusable ancestor would move the focus to
                // it. Resizing a column must leave the focus on the list
                // the keys act on.
                window.prevent_default();
                layout.update(cx, |layout, cx| {
                    match event.click_count {
                        1 => layout.begin_drag(id, event.position.x),
                        2 => {
                            let revision = layout.revision();
                            layout.fit(id);
                            if layout.revision() != revision {
                                cx.notify();
                            }
                        }
                        _ => {}
                    };
                });
            })
            .on_drag(ColumnDrag { layout: layout_id }, |drag, _, _, cx| {
                cx.new(|_| drag.clone())
            })
    }
}

#[cfg(test)]
#[path = "columns_tests.rs"]
mod tests;
