// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A list of entries and a grid of cells: the two collections a view
//! scrolls through, with the stand-ins the host draws for the items it has
//! not been sent yet.
//!
//! A gadget passes every item, built or as a [`RowSource`] that builds the
//! items of a range; the SDK cuts a long collection to the excerpt the host
//! asks for when it sends the tree, and asks a source only for the items it
//! sends.

use super::{EntrySize, placeholder_cell, placeholder_entry};
use crate::primitives::{Section, VirtualGridProps, VirtualListProps};
use crate::text::Line;
use crate::{Key, Primitive, RowSource};

/// How tall a section's header is in a list.
pub const SECTION_HEIGHT: f32 = 28.0;

/// A list of rows, such as `list_entry`s.
#[derive(Debug, Clone, PartialEq)]
pub struct List<A> {
    /// Names the list's excerpt and keeps its scroll offset.
    pub key: Key,
    /// What a screen reader names the list by.
    pub label: Line,
    /// The height of every row.
    pub size: EntrySize,
    /// Built rows (`vec.into()`) or a [`RowSource`].
    pub rows: RowSource<Primitive<A>>,
    /// Each takes a header above its first row.
    pub sections: Vec<Section>,
    /// The list takes the search field's keys, such as the second of two
    /// lists. Without a marked stop the first tabgroup, list or grid in
    /// tree order takes them.
    pub active: bool,
}

impl<A> List<A> {
    /// A list of `rows` of the single entry size, without sections.
    pub fn new(
        key: impl Into<Key>,
        label: impl Into<Line>,
        rows: impl Into<RowSource<Primitive<A>>>,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            size: EntrySize::default(),
            rows: rows.into(),
            sections: Vec::new(),
            active: false,
        }
    }
}

/// The tree of `list`.
pub fn list<A>(list: List<A>) -> Primitive<A> {
    Primitive::from(VirtualListProps {
        key: list.key,
        label: list.label,
        row_height: list.size.height(),
        section_height: (!list.sections.is_empty()).then_some(SECTION_HEIGHT),
        total: None,
        offset: 0,
        rows: list.rows,
        sections: list.sections,
        placeholder: placeholder_entry(list.size),
        scroll_x: false,
        reading: false,
        active: list.active,
    })
}

/// A grid of cells, as many to a line as cells of `min_cell_width` points
/// fit.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid<A> {
    /// Names the grid's excerpt and keeps its scroll offset.
    pub key: Key,
    /// What a screen reader names the grid by.
    pub label: Line,
    /// The narrowest a cell gets, in points.
    pub min_cell_width: f32,
    /// A cell's width over its height.
    pub aspect: f32,
    /// Built cells (`vec.into()`) or a [`RowSource`].
    pub cells: RowSource<Primitive<A>>,
    /// The grid takes the search field's keys, as [`List::active`] does.
    pub active: bool,
}

impl<A> Grid<A> {
    /// A grid of `cells` at least `min_cell_width` points wide, each
    /// `aspect` times as wide as high.
    pub fn new(
        key: impl Into<Key>,
        label: impl Into<Line>,
        min_cell_width: f32,
        aspect: f32,
        cells: impl Into<RowSource<Primitive<A>>>,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            min_cell_width,
            aspect,
            cells: cells.into(),
            active: false,
        }
    }
}

/// The tree of `grid`. A grid has no sections; only a list has them.
pub fn grid<A>(grid: Grid<A>) -> Primitive<A> {
    Primitive::from(VirtualGridProps {
        key: grid.key,
        label: grid.label,
        min_cell_width: grid.min_cell_width,
        aspect: grid.aspect,
        section_height: None,
        total: None,
        offset: 0,
        cells: grid.cells,
        sections: Vec::new(),
        placeholder: placeholder_cell(),
        active: grid.active,
    })
}
