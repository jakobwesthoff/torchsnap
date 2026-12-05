// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A list of entries and a grid of cells: the two collections a view
//! scrolls through, with the stand-ins the host draws for the items it has
//! not been sent yet, and the mark that makes one of them take the search
//! field's keys.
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

/// `rows` of `size`, such as `list_entry`s, under `key`, which names the
/// list's excerpt and keeps its scroll offset; `label` names it for a
/// screen reader. With `sections`, each takes a header above its first row.
/// `rows` is a `Vec` of rows or a [`RowSource`].
pub fn list<A>(
    key: impl Into<Key>,
    label: impl Into<Line>,
    size: EntrySize,
    rows: impl Into<RowSource<Primitive<A>>>,
    sections: Vec<Section>,
) -> Primitive<A> {
    Primitive::from(VirtualListProps {
        key: key.into(),
        label: label.into(),
        row_height: size.height(),
        section_height: (!sections.is_empty()).then_some(SECTION_HEIGHT),
        total: None,
        offset: 0,
        rows: rows.into(),
        sections,
        placeholder: placeholder_entry(size),
        scroll_x: false,
        reading: false,
        active: false,
    })
}

/// `stop`, a list, a grid or a tabgroup, marked as the stop that takes the
/// search field's keys, such as the second of two lists. Without a marked
/// stop the first tabgroup, list or grid in tree order takes them. Any
/// other primitive comes back as it is.
pub fn active<A>(mut stop: Primitive<A>) -> Primitive<A> {
    match &mut stop {
        Primitive::VirtualList(props) => props.active = true,
        Primitive::VirtualGrid(props) => props.active = true,
        Primitive::Tabgroup(props) => props.active = true,
        _ => {}
    }
    stop
}

/// `cells` under `key`, as many to a line as cells of `min_cell_width`
/// points fit, each `aspect` times as wide as high; `label` names the grid
/// for a screen reader. `cells` is a `Vec` of cells or a [`RowSource`].
/// The host refuses a grid with sections, so `sections` stays empty.
// TODO: drop `sections`, which a grid never has, with the next change to
// the kit's calling conventions.
pub fn grid<A>(
    key: impl Into<Key>,
    label: impl Into<Line>,
    min_cell_width: f32,
    aspect: f32,
    cells: impl Into<RowSource<Primitive<A>>>,
    sections: Vec<Section>,
) -> Primitive<A> {
    Primitive::from(VirtualGridProps {
        key: key.into(),
        label: label.into(),
        min_cell_width,
        aspect,
        section_height: (!sections.is_empty()).then_some(SECTION_HEIGHT),
        total: None,
        offset: 0,
        cells: cells.into(),
        sections,
        placeholder: placeholder_cell(),
        active: false,
    })
}
