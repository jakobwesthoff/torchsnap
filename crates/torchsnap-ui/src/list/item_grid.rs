// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A grid of equal cells, such as emoji or pictures, and the caption line
//! that names the selected cell under it.
//!
//! The grid draws the rows it is given and nothing else: the caller works
//! out the columns, which rows are in view and which cell is selected, and
//! hands over cell rows and section headers in order. Every cell has the
//! same box, so the caller knows where any cell is without laying it out.
//!
//! A reader hears the grid as a list of options, each named by its cell's
//! title with its row and column ("crab, row 2, column 3") and its place
//! in the whole collection. A table role is not used: macOS exposes a
//! grid as a table without columns, so the position would not be spoken.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledText,
    Window, div, prelude::FluentBuilder as _, px,
};

use crate::a11y::{Accessible, Role};
use crate::prelude::Selectable as _;
use crate::text::highlight::highlight_ranges;
use crate::theme;

/// What a click or a hover on a cell reports: the cell's index in the
/// whole collection.
type CellHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One cell of the grid.
pub struct GridCell {
    content: AnyElement,
    title: SharedString,
    /// The cell's index in the whole collection, from 0.
    index: usize,
    /// Its row and column in the grid, from 1, as a reader says them.
    row: usize,
    column: usize,
    selected: bool,
}

impl GridCell {
    pub fn new(
        index: usize,
        (row, column): (usize, usize),
        title: impl Into<SharedString>,
        content: impl IntoElement,
    ) -> Self {
        Self {
            content: content.into_any_element(),
            title: title.into(),
            index,
            row,
            column,
            selected: false,
        }
    }

    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn accessible(&self, total: usize) -> Accessible {
        let label = format!("{}, row {}, column {}", self.title, self.row, self.column);
        Accessible::labelled(Role::ListBoxOption, label)
            .in_set(self.index + 1, total)
            .selected(self.selected)
    }
}

/// A row of the grid: a section header the caller draws, or a row of
/// cells.
pub enum GridRow {
    Header(AnyElement),
    Cells(Vec<GridCell>),
}

#[derive(IntoElement)]
pub struct ItemGrid {
    id: ElementId,
    label: SharedString,
    /// Items in the whole collection, also those not drawn.
    total: usize,
    cell_width: f32,
    cell_height: f32,
    rows: Vec<GridRow>,
    on_click: Option<CellHandler>,
    on_hover: Option<CellHandler>,
}

impl ItemGrid {
    /// The width of the ring around the selected cell.
    pub const SELECTION_RING: f32 = 2.0;

    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        total: usize,
        (cell_width, cell_height): (f32, f32),
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            total,
            cell_width,
            cell_height,
            rows: Vec::new(),
            on_click: None,
            on_hover: None,
        }
    }

    #[must_use]
    pub fn rows(mut self, rows: impl IntoIterator<Item = GridRow>) -> Self {
        self.rows.extend(rows);
        self
    }

    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    #[must_use]
    pub fn on_hover(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ItemGrid {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (width, height) = (px(self.cell_width), px(self.cell_height));
        let rows = self.rows.into_iter().map(|row| match row {
            GridRow::Header(header) => header,
            GridRow::Cells(cells) => div()
                .flex()
                .flex_row()
                .children(cells.into_iter().map(|cell| {
                    let accessible = cell.accessible(self.total);
                    let index = cell.index;
                    let on_click = self.on_click.clone();
                    let on_hover = self.on_hover.clone();
                    let element = div()
                        .id(ElementId::named_usize("grid-cell", index))
                        .flex_none()
                        .w(width)
                        .h(height)
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .rounded(px(6.))
                        .border(px(Self::SELECTION_RING))
                        .border_color(if cell.selected {
                            palette.accent
                        } else {
                            gpui::transparent_black()
                        })
                        .when_some(on_click, |element, handler| {
                            element.on_click(move |_, window, cx| handler(index, window, cx))
                        })
                        .when_some(on_hover, |element, handler| {
                            element.on_mouse_move(move |_, window, cx| handler(index, window, cx))
                        })
                        .child(cell.content);
                    accessible.apply(element)
                }))
                .into_any_element(),
        });
        Accessible::labelled(Role::ListBox, self.label.clone())
            .apply(div().id(self.id).flex().flex_col().children(rows))
    }
}

/// The line under a grid that names the selected cell: its title, then
/// its subtitle muted, with the query's matches highlighted in both. A
/// reader already hears the selection through the field's active option,
/// so the caption is hidden from assistive technology.
#[derive(IntoElement)]
pub struct GridCaption {
    title: SharedString,
    title_matches: Vec<usize>,
    subtitle: Option<SharedString>,
    subtitle_matches: Vec<usize>,
}

impl GridCaption {
    /// The caption's height: one 16 point line and 4 points above and
    /// below.
    pub const HEIGHT: f32 = 24.0;

    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            title_matches: Vec::new(),
            subtitle: None,
            subtitle_matches: Vec::new(),
        }
    }

    /// Char indices into the title that the query matched.
    #[must_use]
    pub fn title_matches(mut self, matches: Vec<usize>) -> Self {
        self.title_matches = matches;
        self
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Char indices into the subtitle that the query matched.
    #[must_use]
    pub fn subtitle_matches(mut self, matches: Vec<usize>) -> Self {
        self.subtitle_matches = matches;
        self
    }
}

impl RenderOnce for GridCaption {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let highlight = HighlightStyle {
            color: Some(palette.accent),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let title = StyledText::new(self.title.clone()).with_highlights(highlight_ranges(
            &self.title,
            &self.title_matches,
            highlight,
        ));
        let subtitle = self.subtitle.map(|subtitle| {
            let ranges = highlight_ranges(&subtitle, &self.subtitle_matches, highlight);
            div()
                .text_color(palette.text_muted)
                .truncate()
                .child(StyledText::new(subtitle).with_highlights(ranges))
        });
        Accessible::new(Role::Group).hidden().apply(
            div()
                .id("grid-caption")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .h(px(Self::HEIGHT))
                .px(px(12.))
                .text_size(px(12.))
                .line_height(px(16.))
                .child(
                    div()
                        .flex_none()
                        .text_color(palette.text_primary)
                        .child(title),
                )
                .children(subtitle),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext, div};

    use super::*;
    use crate::test_support::probe;

    #[test]
    fn a_cell_reads_as_its_title_with_its_row_and_column_and_place() {
        let cell = GridCell::new(11, (2, 3), "crab", div()).selected(true);
        assert_eq!(
            cell.accessible(1958),
            Accessible::labelled(Role::ListBoxOption, "crab, row 2, column 3")
                .in_set(12, 1958)
                .selected(true)
        );
    }

    #[gpui::test]
    fn every_cell_takes_the_grids_box(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            let cells = (0..3).map(|index| {
                GridCell::new(
                    index,
                    (1, index + 1),
                    "cell",
                    div()
                        .debug_selector(move || format!("content-{index}"))
                        .size_full(),
                )
            });
            ItemGrid::new("grid", "Emoji", 3, (65.6, 65.6))
                .rows([GridRow::Cells(cells.collect())])
                .into_any_element()
        });
        let first = cx.debug_bounds("content-0").expect("laid out");
        let third = cx.debug_bounds("content-2").expect("laid out");
        // The content sits inside the selection ring's border.
        let inner = 65.6 - 2.0 * ItemGrid::SELECTION_RING;
        assert!((f32::from(first.size.width) - inner).abs() < 0.5);
        assert!((f32::from(first.size.height) - inner).abs() < 0.5);
        assert!((f32::from(third.origin.x - first.origin.x) - 2.0 * 65.6).abs() < 0.5);
    }

    #[gpui::test]
    fn a_header_row_stands_between_cell_rows(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            let row = |row: usize| {
                GridRow::Cells(vec![GridCell::new(
                    row,
                    (row, 1),
                    "cell",
                    div()
                        .debug_selector(move || format!("row-{row}"))
                        .size_full(),
                )])
            };
            ItemGrid::new("grid", "Emoji", 2, (64., 64.))
                .rows([
                    row(1),
                    GridRow::Header(div().h(px(28.)).into_any_element()),
                    row(2),
                ])
                .into_any_element()
        });
        let first = cx.debug_bounds("row-1").expect("laid out");
        let second = cx.debug_bounds("row-2").expect("laid out");
        assert!((f32::from(second.origin.y - first.origin.y) - (64.0 + 28.0)).abs() < 0.5);
    }

    #[gpui::test]
    fn the_caption_is_one_line_high(cx: &mut TestAppContext) {
        let height = crate::test_support::laid_out_height(cx, || {
            GridCaption::new(":crab:")
                .title_matches(vec![1, 2])
                .subtitle("crab")
                .into_any_element()
        });
        assert_eq!(height, GridCaption::HEIGHT);
    }
}
