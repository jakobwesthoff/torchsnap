// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard's view of a tree (the specification's "Tab stops",
//! "Neighbours" and "The search field"): which stop takes the search
//! field's keys, the neighbour of a member, and which keys a group takes
//! from the field.
//!
//! The stops themselves are the kit's (`torchsnap_ui_kit::stops`), which
//! the host's check refuses a tree by, so the keyboard holds what the walk
//! yields. Every stop is named by the same path the renderer names its
//! element by. The owner of the tree moves the selection and the focus
//! with what it finds here.

use std::sync::Arc;

use gpui::{Bounds, Pixels};
use torchsnap_markdown::{Block, Document, Inline};
use torchsnap_ui_kit::stops::{Collection, Group, Stop};
use torchsnap_ui_kit::text;

/// The parsed document of the markdown at a path, as the tree's owner
/// gives it ([`super::TreeOwner::document`]), so the links counted from it
/// are the links the renderer draws.
pub type Documents<'d> = &'d dyn Fn(&str, &text::Block) -> Option<Arc<Document>>;

/// The stop that takes the search field's keys: the first tabgroup, list
/// or grid marked `active`, or else the first tabgroup, list or grid in
/// tree order. A lone actionable does not while any of those exists, so a
/// button above a list leaves the field's arrows to the list, and neither
/// does a list of lines to read, such as code, in which nobody chooses a
/// line. With nothing else to choose in, the first lone actionable does,
/// so the footer names the actions of a view that is only an empty state
/// with actions.
pub fn active_stop(stops: &[Stop]) -> Option<usize> {
    let marked = stops.iter().position(|stop| {
        matches!(
            stop,
            Stop::Group(Group { active: true, .. })
                | Stop::Collection(Collection {
                    active: true,
                    reading: false,
                    ..
                })
        )
    });
    marked
        .or_else(|| {
            stops.iter().position(|stop| {
                matches!(
                    stop,
                    Stop::Group(Group { tabgroup: true, .. })
                        | Stop::Collection(Collection { reading: false, .. })
                )
            })
        })
        .or_else(|| stops.iter().position(|stop| matches!(stop, Stop::Group(_))))
}

/// The links of a markdown document, in the reading order its view gives
/// each its own focus.
pub(super) fn count_links(blocks: &[Block]) -> usize {
    let in_inlines = |inlines: &[Inline]| {
        inlines
            .iter()
            .filter(|inline| inline.link.is_some())
            .count()
    };
    blocks
        .iter()
        .map(|block| match block {
            Block::Heading { inlines, .. } | Block::Paragraph(inlines) => in_inlines(inlines),
            Block::List { items, .. } => items.iter().map(|item| count_links(item)).sum(),
            Block::CodeBlock(_) => 0,
        })
        .sum()
}

// =========================================================
// Neighbours
// =========================================================

/// An arrow key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

/// A member's bounds in plain points, for the comparisons below.
#[derive(Debug, Clone, Copy)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    fn of(bounds: &Bounds<Pixels>) -> Self {
        Self {
            left: f32::from(bounds.origin.x),
            top: f32::from(bounds.origin.y),
            right: f32::from(bounds.origin.x + bounds.size.width),
            bottom: f32::from(bounds.origin.y + bounds.size.height),
        }
    }

    fn overlaps_vertically(&self, other: &Rect) -> bool {
        self.top < other.bottom && other.top < self.bottom
    }

    fn centre_x(&self) -> f32 {
        (self.left + self.right) / 2.0
    }

    fn centre_y(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

/// The member that `arrow` moves to from member `from` of a tabgroup, by
/// the members' bounds in the last frame, or `None` when the selection
/// stays. Right is the member that overlaps `from` vertically and has the
/// nearest left edge to the right; down is the nearest member below. On a
/// tie the one with the nearest centre wins; left and up mirror them.
pub fn neighbour(members: &[Bounds<Pixels>], from: usize, arrow: Arrow) -> Option<usize> {
    let rects: Vec<Rect> = members.iter().map(Rect::of).collect();
    let origin = *rects.get(from)?;
    rects
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != from)
        .filter_map(|(index, rect)| {
            // Each candidate gets its distance along the arrow and, for a
            // tie, the distance of its centre across it.
            let (distance, across) = match arrow {
                Arrow::Right if rect.overlaps_vertically(&origin) && rect.left > origin.left => {
                    (rect.left - origin.left, rect.centre_y() - origin.centre_y())
                }
                Arrow::Left if rect.overlaps_vertically(&origin) && rect.left < origin.left => {
                    (origin.left - rect.left, rect.centre_y() - origin.centre_y())
                }
                Arrow::Down if rect.top > origin.top => {
                    (rect.top - origin.top, rect.centre_x() - origin.centre_x())
                }
                Arrow::Up if rect.top < origin.top => {
                    (origin.top - rect.top, rect.centre_x() - origin.centre_x())
                }
                _ => return None,
            };
            Some((index, distance, across.abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(index, _, _)| index)
}

/// The member that `arrow` moves to from row or cell `from` of a list or
/// grid of `count` members in `columns` columns: right is `from + 1`,
/// down is `from + columns`. A grid has no sections, so its rows are
/// `columns` items each from the first on.
pub fn index_neighbour(from: usize, count: usize, columns: usize, arrow: Arrow) -> Option<usize> {
    let columns = columns.max(1);
    let to = match arrow {
        Arrow::Right => from.checked_add(1)?,
        Arrow::Left => from.checked_sub(1)?,
        Arrow::Down => from.checked_add(columns)?,
        Arrow::Up => from.checked_sub(columns)?,
    };
    (to < count).then_some(to)
}

// =========================================================
// The search field
// =========================================================

/// The arrows a group takes from the search field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Arrows {
    pub up_down: bool,
    pub left_right: bool,
}

impl Arrows {
    const ALL: Arrows = Arrows {
        up_down: true,
        left_right: true,
    };

    fn takes(self, arrow: Arrow) -> bool {
        match arrow {
            Arrow::Up | Arrow::Down => self.up_down,
            Arrow::Left | Arrow::Right => self.left_right,
        }
    }
}

/// The arrows of a tabgroup, from where its members are: members in one
/// column take up and down, members in one row left and right, all others
/// all four. A lone member has no neighbour and takes none.
pub fn group_arrows(members: &[Bounds<Pixels>]) -> Arrows {
    if members.len() < 2 {
        return Arrows::default();
    }
    let rects: Vec<Rect> = members.iter().map(Rect::of).collect();
    let max_left = rects.iter().map(|r| r.left).fold(f32::MIN, f32::max);
    let min_right = rects.iter().map(|r| r.right).fold(f32::MAX, f32::min);
    let max_top = rects.iter().map(|r| r.top).fold(f32::MIN, f32::max);
    let min_bottom = rects.iter().map(|r| r.bottom).fold(f32::MAX, f32::min);
    // Members share a column when one vertical line crosses all of them,
    // and a row when one horizontal line does.
    let column = max_left < min_right;
    let row = max_top < min_bottom;
    match (column, row) {
        (true, false) => Arrows {
            up_down: true,
            left_right: false,
        },
        (false, true) => Arrows {
            up_down: false,
            left_right: true,
        },
        _ => Arrows::ALL,
    }
}

/// The arrows of a list (up and down) or of a grid of `columns` columns
/// (all four, or up and down for one column).
pub fn collection_arrows(grid: bool, columns: usize) -> Arrows {
    Arrows {
        up_down: true,
        left_right: grid && columns > 1,
    }
}

/// A key the search field may give up to the active group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey {
    Arrow(Arrow),
    PageUp,
    PageDown,
    Return,
}

/// Whether the active group with `arrows` takes `key` from the search
/// field: its arrows, PageUp, PageDown and Return. The field keeps the
/// arrows the group does not take.
pub fn group_takes(arrows: Arrows, key: FieldKey) -> bool {
    match key {
        FieldKey::Arrow(arrow) => arrows.takes(arrow),
        FieldKey::PageUp | FieldKey::PageDown | FieldKey::Return => true,
    }
}

#[cfg(test)]
#[path = "stops_tests.rs"]
mod tests;
