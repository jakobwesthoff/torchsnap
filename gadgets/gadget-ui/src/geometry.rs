// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where every row, cell row and section header of a collection stands,
//! from known heights alone. The SDK, core and the launcher compute the
//! same positions from the same numbers, so the window the host asks for
//! and the rows it draws agree without measuring anything.
//!
//! A list has one row height for all its items; a grid has one cell box.
//! A titled section adds one header above its items, and in a grid every
//! section starts a new cell row. One untitled section is a flat list.

use std::ops::Range;

use crate::layout::{ROW_HEIGHT, SECTION_HEADER_HEIGHT};

/// The height class of a list's rows: a title with one, two or three
/// subtitle lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum RowSize {
    #[default]
    Single,
    Double,
    Triple,
}

impl RowSize {
    /// The height of one row in points.
    pub fn points(self) -> f32 {
        match self {
            RowSize::Single => ROW_HEIGHT,
            RowSize::Double => 76.0,
            RowSize::Triple => 96.0,
        }
    }
}

/// The size class of a grid's cells, by the narrowest a cell may get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CellSize {
    Small,
    Medium,
    Large,
}

impl CellSize {
    /// The narrowest a cell of this class is drawn, in points.
    pub fn min_width(self) -> f32 {
        match self {
            CellSize::Small => 64.0,
            CellSize::Medium => 120.0,
            CellSize::Large => 200.0,
        }
    }
}

/// The shape of a grid's cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Aspect {
    Square,
    /// Wider than tall, 4:3.
    Landscape,
    /// Taller than wide, 3:4.
    Portrait,
}

impl Aspect {
    /// A cell's height for its width.
    pub fn height_for(self, width: f32) -> f32 {
        match self {
            Aspect::Square => width,
            Aspect::Landscape => width * 3.0 / 4.0,
            Aspect::Portrait => width * 4.0 / 3.0,
        }
    }
}

/// How a collection lays out its items: rows of one height class, or a
/// grid of cells of one size class and shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CollectionLayout {
    Rows(RowSize),
    Grid(CellSize, Aspect),
}

/// A grid has at most this many columns, however wide its pane.
pub const MAX_COLUMNS: u32 = 12;

/// The columns and the cell box of a grid in a pane of a given width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridGeometry {
    pub columns: u32,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl GridGeometry {
    /// As many columns as cells of at least `size`'s width fit into
    /// `width` (1 to [`MAX_COLUMNS`]), sharing the width evenly.
    /// `width` is the room inside the grid's insets.
    pub fn fit(width: f32, size: CellSize, aspect: Aspect) -> Self {
        let fitting = (width / size.min_width()).floor();
        let columns = if fitting.is_finite() && fitting >= 1.0 {
            (fitting as u32).min(MAX_COLUMNS)
        } else {
            1
        };
        let cell_width = width.max(0.0) / columns as f32;
        Self {
            columns,
            cell_width,
            cell_height: aspect.height_for(cell_width),
        }
    }
}

/// How a collection lays out its items.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LayoutGeometry {
    Rows(RowSize),
    Grid(GridGeometry),
}

impl LayoutGeometry {
    fn columns(self) -> u32 {
        match self {
            LayoutGeometry::Rows(_) => 1,
            LayoutGeometry::Grid(grid) => grid.columns.max(1),
        }
    }

    fn row_height(self) -> f32 {
        match self {
            LayoutGeometry::Rows(size) => size.points(),
            LayoutGeometry::Grid(grid) => grid.cell_height,
        }
    }
}

/// One section as the geometry reads it: whether it has a header, and
/// how many items it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionSpan {
    pub titled: bool,
    pub count: u32,
}

/// What stands at a height of the collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// The header of the section at this position in the table.
    Header(usize),
    /// The item of a list row, or the first item of a grid's cell row.
    Item(u32),
}

/// Where a key press takes the selection from an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    To(u32),
    /// Up from the first row: to the inline above the list, or nowhere.
    Above,
    /// The selection stays where it is.
    Stay,
}

/// A section with its place: the index of its first item, its top and
/// the cell rows before it.
#[derive(Debug, Clone, Copy)]
struct Placed {
    first: u32,
    count: u32,
    top: f32,
    header: f32,
    rows: u32,
    rows_before: u32,
}

impl Placed {
    fn end(&self) -> u32 {
        self.first + self.count
    }

    fn rows_top(&self) -> f32 {
        self.top + self.header
    }

    fn bottom(&self, row_height: f32) -> f32 {
        self.rows_top() + self.rows as f32 * row_height
    }
}

/// The positions of a collection's rows or cell rows and headers. Every
/// query is a binary search over the sections and arithmetic inside one.
#[derive(Debug, Clone)]
pub struct CollectionGeometry {
    layout: LayoutGeometry,
    sections: Vec<Placed>,
    total: u32,
    total_height: f32,
}

impl CollectionGeometry {
    pub fn new(sections: &[SectionSpan], layout: LayoutGeometry) -> Self {
        let columns = layout.columns();
        let row_height = layout.row_height();
        let mut placed = Vec::with_capacity(sections.len());
        let (mut first, mut top, mut rows_before) = (0u32, 0f32, 0u32);
        for span in sections {
            let header = if span.titled {
                SECTION_HEADER_HEIGHT
            } else {
                0.0
            };
            let rows = span.count.div_ceil(columns);
            let section = Placed {
                first,
                count: span.count,
                top,
                header,
                rows,
                rows_before,
            };
            top = section.bottom(row_height);
            first += span.count;
            rows_before += rows;
            placed.push(section);
        }
        Self {
            layout,
            sections: placed,
            total: first,
            total_height: top,
        }
    }

    pub fn layout(&self) -> LayoutGeometry {
        self.layout
    }

    /// How many items the collection holds.
    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn total_height(&self) -> f32 {
        self.total_height
    }

    /// The height of one row, or of one cell row of a grid.
    pub fn row_height(&self) -> f32 {
        self.layout.row_height()
    }

    /// The section that holds item `index`, which must be below the total.
    fn section_of(&self, index: u32) -> &Placed {
        let after = self
            .sections
            .partition_point(|section| section.first <= index);
        // A section without items shares its first index with the next
        // one, so the search goes back to the section that holds the index.
        self.sections[..after]
            .iter()
            .rev()
            .find(|section| (section.first..section.end()).contains(&index))
            .expect("an index below the total lies in a section")
    }

    /// The top of item `index`'s row or cell row. An index at or past the
    /// total gives the total height.
    pub fn item_top(&self, index: u32) -> f32 {
        if index >= self.total {
            return self.total_height;
        }
        let section = self.section_of(index);
        let row = (index - section.first) / self.layout.columns();
        section.rows_top() + row as f32 * self.row_height()
    }

    /// The cell row of item `index` counted over the whole collection,
    /// headers left out, and its column; both from 0. A list has one
    /// column, so its rows are its items.
    pub fn row_of(&self, index: u32) -> (u32, u32) {
        let index = index.min(self.total.saturating_sub(1));
        if self.total == 0 {
            return (0, 0);
        }
        let section = self.section_of(index);
        let columns = self.layout.columns();
        let local = index - section.first;
        (section.rows_before + local / columns, local % columns)
    }

    /// What stands at height `y`: a header, a row's item, or nothing below
    /// the last row.
    pub fn item_at(&self, y: f32) -> Option<At> {
        if !(0.0..self.total_height).contains(&y) {
            return None;
        }
        let row_height = self.row_height();
        let position = self
            .sections
            .partition_point(|section| section.bottom(row_height) <= y);
        let section = self.sections.get(position)?;
        if y < section.rows_top() {
            return Some(At::Header(position));
        }
        let row = ((y - section.rows_top()) / row_height) as u32;
        let first = section.first + row.min(section.rows.saturating_sub(1)) * self.layout.columns();
        Some(At::Item(first))
    }

    /// The items whose rows or cell rows intersect the heights `range`.
    pub fn items_in(&self, range: Range<f32>) -> Range<u32> {
        let start = self.first_item_ending_after(range.start);
        let end = self.end_of_items_starting_before(range.end);
        start..end.max(start)
    }

    /// The first item whose row reaches below `y`.
    fn first_item_ending_after(&self, y: f32) -> u32 {
        let row_height = self.row_height();
        let position = self
            .sections
            .partition_point(|section| section.bottom(row_height) <= y);
        let Some(section) = self.sections.get(position) else {
            return self.total;
        };
        if y < section.rows_top() {
            return section.first;
        }
        let row = ((y - section.rows_top()) / row_height).floor() as u32;
        (section.first + row * self.layout.columns()).min(section.end())
    }

    /// One past the last item whose row starts above `y`.
    fn end_of_items_starting_before(&self, y: f32) -> u32 {
        let row_height = self.row_height();
        let after = self.sections.partition_point(|section| section.top < y);
        let Some(section) = after.checked_sub(1).map(|last| &self.sections[last]) else {
            return 0;
        };
        if y <= section.rows_top() {
            return section.first;
        }
        let rows = ((y - section.rows_top()) / row_height).ceil() as u32;
        (section.first + rows * self.layout.columns()).min(section.end())
    }

    /// How many items one viewport of `height` shows: at least one row,
    /// and in a grid every cell of the rows that fit.
    pub fn page_items(&self, height: f32) -> u32 {
        self.page_rows(height) * self.layout.columns()
    }

    fn page_rows(&self, height: f32) -> u32 {
        ((height / self.row_height()).floor() as u32).max(1)
    }

    // =========================================================
    // Moving the selection
    // =========================================================

    /// One item back, across rows and sections; nothing before the first.
    pub fn left(&self, index: u32) -> Move {
        if index == 0 || index >= self.total {
            Move::Stay
        } else {
            Move::To(index - 1)
        }
    }

    /// One item on, across rows and sections; nothing after the last.
    pub fn right(&self, index: u32) -> Move {
        if index + 1 >= self.total {
            Move::Stay
        } else {
            Move::To(index + 1)
        }
    }

    /// The item one cell row up in `index`'s column, clamped to the last
    /// cell of a shorter row; from a section's first row into the last row
    /// of the section above. [`Move::Above`] from the collection's first
    /// row.
    pub fn up(&self, index: u32) -> Move {
        self.step_up(index, self.column(index))
    }

    /// The item one cell row down in `index`'s column, clamped to the last
    /// cell of a shorter row; from a section's last row into the first row
    /// of the section below. [`Move::Stay`] on the last row.
    pub fn down(&self, index: u32) -> Move {
        self.step_down(index, self.column(index))
    }

    /// Up by as many cell rows as a viewport of `height` shows, keeping
    /// the column. A crossed header takes its height of the page.
    pub fn page_up(&self, index: u32, height: f32) -> Move {
        self.page(index, height, |geometry, at, column| {
            geometry.step_up(at, column)
        })
    }

    /// Down by as many cell rows as a viewport of `height` shows, keeping
    /// the column. A crossed header takes its height of the page.
    pub fn page_down(&self, index: u32, height: f32) -> Move {
        self.page(index, height, |geometry, at, column| {
            geometry.step_down(at, column)
        })
    }

    fn column(&self, index: u32) -> u32 {
        if index >= self.total {
            return 0;
        }
        let section = self.section_of(index);
        (index - section.first) % self.layout.columns()
    }

    /// Repeat `step` while the page has room for another row. Each step
    /// costs one row height, and a step into another titled section also
    /// its header. The first step always runs, so a page key moves at
    /// least as far as an arrow key.
    fn page(&self, index: u32, height: f32, step: impl Fn(&Self, u32, u32) -> Move) -> Move {
        if index >= self.total {
            return Move::Stay;
        }
        let column = self.column(index);
        let mut at = index;
        let mut room = height;
        let mut moved = false;
        loop {
            let next = match step(self, at, column) {
                Move::To(next) => next,
                Move::Above if !moved => return Move::Above,
                _ => break,
            };
            // Between two sections the selection passes the lower one's
            // header, going up or down.
            let mut cost = self.row_height();
            let (from, to) = (self.section_of(at), self.section_of(next));
            if from.first != to.first {
                cost += if to.first > from.first {
                    to.header
                } else {
                    from.header
                };
            }
            if moved && cost > room {
                break;
            }
            room -= cost;
            at = next;
            moved = true;
        }
        if moved { Move::To(at) } else { Move::Stay }
    }

    /// One cell row up, aiming at `column`.
    fn step_up(&self, index: u32, column: u32) -> Move {
        if index >= self.total {
            return Move::Stay;
        }
        let columns = self.layout.columns();
        let section = *self.section_of(index);
        let row = (index - section.first) / columns;
        if row > 0 {
            let target = section.first + (row - 1) * columns + column;
            return Move::To(target.min(section.end() - 1));
        }
        match self.section_before(&section) {
            Some(above) => Move::To(self.in_last_row(above, column)),
            None => Move::Above,
        }
    }

    /// One cell row down, aiming at `column`.
    fn step_down(&self, index: u32, column: u32) -> Move {
        if index >= self.total {
            return Move::Stay;
        }
        let columns = self.layout.columns();
        let section = *self.section_of(index);
        let row = (index - section.first) / columns;
        if row + 1 < section.rows {
            let target = section.first + (row + 1) * columns + column;
            return Move::To(target.min(section.end() - 1));
        }
        match self.section_after(&section) {
            Some(below) => Move::To((below.first + column).min(below.end() - 1)),
            None => Move::Stay,
        }
    }

    /// The nearest section above `section` that holds an item.
    fn section_before(&self, section: &Placed) -> Option<Placed> {
        self.sections
            .iter()
            .rev()
            .find(|other| other.count > 0 && other.end() <= section.first)
            .copied()
    }

    /// The nearest section below `section` that holds an item.
    fn section_after(&self, section: &Placed) -> Option<Placed> {
        self.sections
            .iter()
            .find(|other| other.count > 0 && other.first >= section.end())
            .copied()
    }

    /// The item in `column` of `section`'s last cell row, or that row's
    /// last item when the row is shorter.
    fn in_last_row(&self, section: Placed, column: u32) -> u32 {
        let columns = self.layout.columns();
        let last_row_first = section.first + (section.rows - 1) * columns;
        (last_row_first + column).min(section.end() - 1)
    }
}

/// How a split below other content shares the room: the list pane keeps
/// at least one row (or cell row) of its class, and the content above
/// gets the rest, clipped when it is taller. A room below one row goes to
/// the pane alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitRoom {
    pub above: f32,
    pub pane: f32,
}

/// The share of `room` for content `above` points tall and for the split
/// below it, whose list lays out as `layout`.
pub fn split_room(room: f32, above: f32, layout: LayoutGeometry) -> SplitRoom {
    let floor = layout.row_height().min(room);
    let pane = (room - above).max(floor);
    SplitRoom {
        above: room - pane,
        pane,
    }
}
