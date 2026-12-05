// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's list: its sections with their headers, its rows with icon,
//! title, subtitle and accessories, an inert slot as a placeholder the
//! user can select but not act on, and the empty state.
//!
//! Only the rows inside the visible range and one page above and below it
//! are built. Every row of a list has the same height and every titled
//! section one header, so the model crate's `CollectionGeometry` places
//! all rows without measuring, and two spacers stand for the rows that
//! are not built.

use std::ops::Range;

use torchsnap_gadget_ui::filter::Filtered;
use torchsnap_gadget_ui::ui::geometry::{
    CollectionGeometry, GridGeometry, LayoutGeometry, SectionSpan,
};
use torchsnap_gadget_ui::ui::layout::{GRID_INSET, SECTION_HEADER_HEIGHT};
use torchsnap_gadget_ui::ui::{CollectionLayout, RowSize};
use torchsnap_gadget_ui_host::model::{ValidCollection, ValidSlot};

/// One section of what the list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ShownSection {
    pub(super) title: Option<String>,
    pub(super) rows: ShownRows,
}

/// The places of one shown section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ShownRows {
    /// The places the host's matcher kept, with its highlights.
    Listed(Vec<ShownRow>),
    /// Every place from `first`, counted over the whole list, as a long
    /// list has them: a row is read from the list only when it is built.
    Run { first: usize, count: usize },
}

impl ShownRows {
    pub(super) fn len(&self) -> usize {
        match self {
            ShownRows::Listed(rows) => rows.len(),
            ShownRows::Run { count, .. } => *count,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The `n`th place of the section, with the highlights it shows.
    pub(super) fn row<I>(&self, n: usize, collection: &ValidCollection<I>) -> ShownRow {
        match self {
            ShownRows::Listed(rows) => rows[n].clone(),
            ShownRows::Run { first, .. } => {
                let index = first + n;
                let item = held(collection, index).and_then(|slot| slot.item());
                ShownRow {
                    index,
                    title_highlights: item
                        .map(|item| item.title_highlights().to_vec())
                        .unwrap_or_default(),
                    subtitle_highlights: item
                        .map(|item| item.subtitle_highlights().to_vec())
                        .unwrap_or_default(),
                }
            }
        }
    }
}

/// One place of the list as it shows, with the query's matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ShownRow {
    /// The place in the whole list the gadget has, held or not.
    pub(super) index: usize,
    pub(super) title_highlights: Vec<u32>,
    pub(super) subtitle_highlights: Vec<u32>,
}

/// The slot the tree holds for place `index` of the whole list: `None` for
/// a place outside the window it carries.
pub(crate) fn held<I>(collection: &ValidCollection<I>, index: usize) -> Option<&ValidSlot<I>> {
    let local = index.checked_sub(collection.offset() as usize)?;
    collection.items().get(local)
}

/// The sections and places `collection` shows: all of them, or the ones
/// the host's matcher kept for the query (`filtered`). A filtered section
/// without matches goes, header and all. The host filters only a list it
/// holds whole.
pub(super) fn shown<I>(
    collection: &ValidCollection<I>,
    filtered: Option<&Filtered>,
) -> Vec<ShownSection> {
    let sections = collection.sections();
    match filtered {
        Some(filtered) => filtered
            .sections
            .iter()
            .filter(|section| !section.items.is_empty())
            .map(|section| ShownSection {
                title: sections
                    .get(section.section)
                    .and_then(|run| run.title().map(str::to_owned)),
                rows: ShownRows::Listed(
                    section
                        .items
                        .iter()
                        .map(|item| ShownRow {
                            index: item.index,
                            title_highlights: item.title_highlights.clone(),
                            subtitle_highlights: item.subtitle_highlights.clone(),
                        })
                        .collect(),
                ),
            })
            .collect(),
        None => sections
            .iter()
            .map(|run| ShownSection {
                title: run.title().map(str::to_owned),
                rows: ShownRows::Run {
                    first: run.items().start,
                    count: run.items().len(),
                },
            })
            .collect(),
    }
}

/// The order of the places a list shows: the matcher's, or every place of
/// the whole list in turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListOrder {
    Filtered(Vec<usize>),
    Whole(usize),
}

impl ListOrder {
    pub fn len(&self) -> usize {
        match self {
            ListOrder::Filtered(order) => order.len(),
            ListOrder::Whole(total) => *total,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The place at `position` of the order.
    pub fn index(&self, position: usize) -> Option<usize> {
        match self {
            ListOrder::Filtered(order) => order.get(position).copied(),
            ListOrder::Whole(total) => (position < *total).then_some(position),
        }
    }

    /// Where place `index` stands in the order.
    pub fn position(&self, index: usize) -> Option<usize> {
        match self {
            ListOrder::Filtered(order) => order.iter().position(|&place| place == index),
            ListOrder::Whole(total) => (index < *total).then_some(index),
        }
    }
}

/// How `collection`'s items stand in a list `width` points wide: rows of
/// their height class, or as many grid columns as fit between the grid's
/// insets.
pub(super) fn layout_geometry<I>(collection: &ValidCollection<I>, width: f32) -> LayoutGeometry {
    match collection.layout() {
        CollectionLayout::Rows(size) => LayoutGeometry::Rows(size),
        CollectionLayout::Grid(size, aspect) => {
            LayoutGeometry::Grid(GridGeometry::fit(width - 2.0 * GRID_INSET, size, aspect))
        }
        // A layout the host does not know yet reads as the plain list.
        _ => LayoutGeometry::Rows(RowSize::Single),
    }
}

/// The height class of the rows of a list laid out as `layout`; a grid's
/// cells take no row class.
pub(super) fn row_size(layout: LayoutGeometry) -> RowSize {
    match layout {
        LayoutGeometry::Rows(size) => size,
        LayoutGeometry::Grid(_) => RowSize::Single,
    }
}

/// The height of one row of `layout`, or of one row of cells.
pub(super) fn first_row_height(layout: LayoutGeometry) -> f32 {
    match layout {
        LayoutGeometry::Rows(size) => size.points(),
        LayoutGeometry::Grid(grid) => grid.cell_height,
    }
}

/// Where the shown rows or cells stand.
pub(super) fn geometry(sections: &[ShownSection], layout: LayoutGeometry) -> CollectionGeometry {
    let spans: Vec<SectionSpan> = sections
        .iter()
        .map(|section| SectionSpan {
            titled: section.title.is_some(),
            count: u32::try_from(section.rows.len()).unwrap_or(u32::MAX),
        })
        .collect();
    CollectionGeometry::new(&spans, layout)
}

/// What of the list is built for one frame: the shown rows by their
/// position in the shown list, and the room above and below them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Built {
    pub(super) rows: Range<u32>,
    pub(super) above: f32,
    pub(super) below: f32,
}

/// The rows a frame builds: the ones `viewport` points high at `scroll`
/// show, and one viewport above and below, so a page key or a short
/// scroll finds its rows built.
pub(super) fn built(geometry: &CollectionGeometry, scroll: f32, viewport: f32) -> Built {
    let margin = viewport.max(geometry.row_height());
    let from = (scroll - margin).max(0.0);
    let to = scroll + viewport + margin;
    let rows = geometry.items_in(from..to);
    if rows.is_empty() {
        return Built {
            rows,
            above: 0.0,
            below: geometry.total_height(),
        };
    }
    // A section whose first row is built shows its header too, so the
    // room above ends at the header.
    let above = (geometry.item_top(rows.start) - header_above(geometry, rows.start)).max(0.0);
    let bottom = geometry.item_top(rows.end - 1) + geometry.row_height();
    Built {
        above,
        below: (geometry.total_height() - bottom).max(0.0),
        rows,
    }
}

/// The height of the header that stands right above shown row `index`,
/// 0 when the row is not its section's first or the section has none.
fn header_above(geometry: &CollectionGeometry, index: u32) -> f32 {
    let top = geometry.item_top(index);
    match index.checked_sub(1) {
        // The row above ends where this one starts, unless a header
        // stands between them.
        Some(previous) if geometry.item_top(previous) + geometry.row_height() >= top => 0.0,
        Some(_) => SECTION_HEADER_HEIGHT,
        None if top > 0.0 => SECTION_HEADER_HEIGHT,
        None => 0.0,
    }
}

/// The places of `collection` the list shows, in order: the ones the
/// matcher kept, or every place of the whole list.
pub(super) fn shown_order<I>(
    collection: &ValidCollection<I>,
    filtered: Option<&Filtered>,
) -> ListOrder {
    match filtered {
        Some(_) => ListOrder::Filtered(
            shown(collection, filtered)
                .iter()
                .flat_map(|section| {
                    (0..section.rows.len()).map(move |n| section.rows.row(n, collection).index)
                })
                .collect(),
        ),
        None => ListOrder::Whole(collection.total() as usize),
    }
}
