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
use torchsnap_gadget_ui::ui::geometry::{CollectionGeometry, LayoutGeometry, SectionSpan};
use torchsnap_gadget_ui::ui::layout::SECTION_HEADER_HEIGHT;
use torchsnap_gadget_ui::ui::{CollectionLayout, RowSize, ValidCollection};

/// One section of what the list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ShownSection {
    pub(super) title: Option<String>,
    pub(super) rows: Vec<ShownRow>,
}

/// One place of the list as it shows, with the query's matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ShownRow {
    /// The place in the list the gadget sent.
    pub(super) index: usize,
    pub(super) title_highlights: Vec<u32>,
    pub(super) subtitle_highlights: Vec<u32>,
}

/// The sections and rows `collection` shows: all of them, or the ones the
/// host's matcher kept for the query (`filtered`). A filtered section
/// without matches goes, header and all.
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
                rows: section
                    .items
                    .iter()
                    .map(|item| ShownRow {
                        index: item.index,
                        title_highlights: item.title_highlights.clone(),
                        subtitle_highlights: item.subtitle_highlights.clone(),
                    })
                    .collect(),
            })
            .collect(),
        None => sections
            .iter()
            .map(|run| ShownSection {
                title: run.title().map(str::to_owned),
                rows: run
                    .items()
                    .map(|index| {
                        let item = collection.items().get(index).and_then(|slot| slot.item());
                        ShownRow {
                            index,
                            title_highlights: item
                                .map(|item| item.title_highlights().to_vec())
                                .unwrap_or_default(),
                            subtitle_highlights: item
                                .map(|item| item.subtitle_highlights().to_vec())
                                .unwrap_or_default(),
                        }
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The height class of `collection`'s rows.
pub(super) fn row_size<I>(collection: &ValidCollection<I>) -> RowSize {
    match collection.layout() {
        CollectionLayout::Rows(size) => size,
        // TODO: draw a grid's cells (01M7V7S7GEAMJ0HYW73H71H8DN-add-large-collections-the-grid-and-the-detail-pane-to-launcher-views.md);
        // until then its items are rows.
        CollectionLayout::Grid(..) => RowSize::Single,
    }
}

/// Where the shown rows stand.
pub(super) fn geometry(sections: &[ShownSection], size: RowSize) -> CollectionGeometry {
    let spans: Vec<SectionSpan> = sections
        .iter()
        .map(|section| SectionSpan {
            titled: section.title.is_some(),
            count: u32::try_from(section.rows.len()).unwrap_or(u32::MAX),
        })
        .collect();
    CollectionGeometry::new(&spans, LayoutGeometry::Rows(size))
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

/// The places of `collection` the list shows, in order: all of them, or
/// the ones the matcher kept.
pub(super) fn shown_order<I>(
    collection: &ValidCollection<I>,
    filtered: Option<&Filtered>,
) -> Vec<usize> {
    shown(collection, filtered)
        .into_iter()
        .flat_map(|section| section.rows.into_iter().map(|row| row.index))
        .collect()
}
