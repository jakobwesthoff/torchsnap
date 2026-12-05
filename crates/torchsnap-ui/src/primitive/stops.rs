// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard's view of a tree (the specification's "Tab stops",
//! "Neighbours" and "The search field"): the tab stops in tree order, the
//! group that takes the search field's keys, the neighbour of a member,
//! and which keys a group takes from the field.
//!
//! The tree is not changed for the keyboard; the walk reads it as the
//! renderer draws it, and names every stop by the same path the renderer
//! names its element by. The owner of the tree moves the selection and
//! the focus with what it finds here.

use std::sync::Arc;

use gpui::{Bounds, Pixels, SharedString};
use torchsnap_markdown::{Block, Document, Inline};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::path::{self, key_of};
use torchsnap_ui_kit::text;

/// The parsed document of the markdown at a path, as the tree's owner
/// gives it ([`super::TreeOwner::document`]), so the links counted here
/// are the links the renderer draws.
pub type Documents<'d> = &'d dyn Fn(&str, &text::Block) -> Option<Arc<Document>>;

// =========================================================
// Tab stops
// =========================================================

/// One stop of the Tab walk.
#[derive(Debug, Clone, PartialEq)]
pub enum TabStop {
    /// Actionables: the members of a tabgroup, or a lone actionable outside
    /// one. `members` are the actionables' paths in tree order; the arrows
    /// move the selection between them.
    Group {
        path: SharedString,
        members: Vec<SharedString>,
        /// Whether the stop is a tabgroup rather than a lone actionable.
        tabgroup: bool,
        /// The tabgroup is marked to take the search field's keys.
        active: bool,
        /// The key of the member the tabgroup starts on.
        initial: Option<String>,
    },
    /// A virtual list or grid, whose members are its rows or cells.
    /// `reading` marks a list of lines to read, such as code.
    Collection {
        path: SharedString,
        grid: bool,
        reading: bool,
    },
    /// A scrolling `div`, without members: the arrows scroll it.
    Scroller { path: SharedString },
    /// Link `index`, in reading order, of the markdown at `path`.
    Link { path: SharedString, index: usize },
}

/// The tab stops of `tree`, in tree order, as the renderer draws it under
/// the root segment `root`, with the markdown links of the documents
/// `documents` gives. While the tree shows an overlay, the overlay keeps
/// the focus inside, so only its stops count.
pub fn tab_stops<A>(tree: &Primitive<A>, root: &str, documents: Documents<'_>) -> Vec<TabStop> {
    let mut walk = Walk {
        stops: Vec::new(),
        overlay: None,
        documents,
    };
    walk.node(tree, &path::child(root, key_of(tree), 0).into(), None);
    walk.overlay.unwrap_or(walk.stops)
}

/// The path of what Ctrl+D and Ctrl+U scroll from the search field, as
/// the renderer draws `tree` under `root`: the scrolling `div` marked
/// `scroll_from_field`, such as a detail pane, which the host lets a tree
/// have one of, or without one the first list of lines to read
/// (`reading`), such as unwrapped code.
pub fn scroll_from_field<A>(tree: &Primitive<A>, root: &str) -> Option<SharedString> {
    fn find<A>(
        node: &Primitive<A>,
        at: &str,
        wanted: &dyn Fn(&Primitive<A>) -> bool,
    ) -> Option<SharedString> {
        if wanted(node) {
            return Some(at.into());
        }
        let below = |child: &Primitive<A>, position: usize| {
            find(child, &path::child(at, key_of(child), position), wanted)
        };
        match node {
            Primitive::Div(props) => props
                .children
                .iter()
                .enumerate()
                .find_map(|(position, child)| below(child, position)),
            Primitive::Actionable(props) => below(&props.child, 0),
            Primitive::Tabgroup(props) => below(&props.child, 0),
            Primitive::Overlay(props) => below(&props.child, 0),
            Primitive::Animate(props) => below(&props.child, 0),
            // The rows of a list or grid stand in an excerpt that moves, so a
            // detail pane is never one of them.
            _ => None,
        }
    }
    let at = path::child(root, key_of(tree), 0);
    find(
        tree,
        &at,
        &|node| matches!(node, Primitive::Div(props) if props.scroll_from_field),
    )
    .or_else(|| {
        find(
            tree,
            &at,
            &|node| matches!(node, Primitive::VirtualList(props) if props.reading),
        )
    })
}

/// The key path the host names the node at `path` by: the keys of its
/// keyed ancestors and its own, without `root` and the positions of
/// unkeyed nodes. A list's or grid's key path names its excerpt.
pub fn key_path_of(path: &str, root: &str) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .split('/')
        .filter(|segment| !segment.is_empty() && !segment.starts_with('#'))
        .collect::<Vec<_>>()
        .join("/")
}

/// The stop that takes the search field's keys: the first tabgroup marked
/// `active`, or else the first tabgroup, list or grid in tree order. A
/// lone actionable never does, so a button above a list leaves the
/// field's arrows to the list, and neither does a list of lines to read,
/// such as code, in which nobody chooses a line.
pub fn active_stop(stops: &[TabStop]) -> Option<usize> {
    let marked = stops
        .iter()
        .position(|stop| matches!(stop, TabStop::Group { active: true, .. }));
    marked.or_else(|| {
        stops.iter().position(|stop| {
            matches!(
                stop,
                TabStop::Group { tabgroup: true, .. } | TabStop::Collection { reading: false, .. }
            )
        })
    })
}

struct Walk<'d> {
    stops: Vec<TabStop>,
    /// The stops inside the overlay, once the walk met one.
    overlay: Option<Vec<TabStop>>,
    documents: Documents<'d>,
}

impl Walk<'_> {
    /// Walks `node` at `path`; `group` holds the members of the tabgroup
    /// the walk is in.
    fn node<A>(
        &mut self,
        node: &Primitive<A>,
        path: &SharedString,
        mut group: Option<&mut Vec<SharedString>>,
    ) {
        match node {
            Primitive::Actionable(_) => match group {
                Some(members) => members.push(path.clone()),
                None => self.stops.push(TabStop::Group {
                    path: path.clone(),
                    members: vec![path.clone()],
                    tabgroup: false,
                    active: false,
                    initial: None,
                }),
            },
            Primitive::Tabgroup(props) => {
                // The stop goes in before the stops found inside the group,
                // such as a link in it, which keeps tree order.
                let at = self.stops.len();
                let mut members = Vec::new();
                self.only_child(&props.child, path, Some(&mut members));
                self.stops.insert(
                    at,
                    TabStop::Group {
                        path: path.clone(),
                        members,
                        tabgroup: true,
                        active: props.active,
                        initial: props.initial.clone(),
                    },
                );
            }
            Primitive::Div(props) => {
                if props.overflow.scrolls() {
                    self.stops.push(TabStop::Scroller { path: path.clone() });
                }
                for (position, child) in props.children.iter().enumerate() {
                    let child_at = path::child(path, key_of(child), position).into();
                    self.node(child, &child_at, group.as_deref_mut());
                }
            }
            Primitive::VirtualList(props) => self.stops.push(TabStop::Collection {
                path: path.clone(),
                grid: false,
                reading: props.reading,
            }),
            Primitive::VirtualGrid(_) => self.stops.push(TabStop::Collection {
                path: path.clone(),
                grid: true,
                reading: false,
            }),
            Primitive::Markdown(props) => {
                let links = (self.documents)(path, &props.source)
                    .map_or(0, |document| count_links(&document.blocks));
                self.stops.extend((0..links).map(|index| TabStop::Link {
                    path: path.clone(),
                    index,
                }));
            }
            Primitive::Overlay(props) => {
                // The overlay's stops are gathered on their own; the host
                // check lets a tree have one overlay.
                let outside = std::mem::take(&mut self.stops);
                self.only_child(&props.child, path, None);
                self.overlay = Some(std::mem::replace(&mut self.stops, outside));
            }
            Primitive::Animate(props) => self.only_child(&props.child, path, group),
            Primitive::Text(_) | Primitive::Time(_) | Primitive::Icon(_) | Primitive::Image(_) => {}
        }
    }

    fn only_child<A>(
        &mut self,
        child: &Primitive<A>,
        path: &str,
        group: Option<&mut Vec<SharedString>>,
    ) {
        self.node(child, &path::child(path, key_of(child), 0).into(), group);
    }
}

/// The links of a markdown document, in the reading order its view gives
/// each its own focus.
fn count_links(blocks: &[Block]) -> usize {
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
/// down is `from + columns`.
// TODO: a section starts a new row in a grid, so down from the last row
// of a section lands one row early; the index walk takes the section
// table once a grid with sections is drawn from primitives.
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
