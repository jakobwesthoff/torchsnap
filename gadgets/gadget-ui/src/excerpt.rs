// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The excerpts of a view's lists and grids: which part of each long
//! collection one tree carries.
//!
//! A view returns every row of its collections from `view`, built or as a
//! [`RowSource`] that builds the rows of a range. The caller of `view` (the
//! SDK for a WASM gadget, the host for a native one) passes the finished
//! tree through [`render`], which cuts each collection too long to send
//! whole to the excerpt the host asked for at its key path, sets its
//! `total` and `offset`, and writes the tree. A collection short enough
//! goes whole. A source is asked only for the rows the excerpt may send,
//! and for the rows before a key the excerpt centres on.

use std::ops::Range;

use crate::encode::{EncodeError, encode_tree};
use crate::limits::{MAX_COLLECTION_POINTS, MAX_SECTIONS, MAX_TREE_NODES};
use crate::wire::TreeJson;
use torchsnap_ui_kit::primitives::{ImageSource, Section};
use torchsnap_ui_kit::{Key, Primitive, RowSource, path};

/// The most items a collection sends whole: one of at most this many items
/// whose nodes stay under [`MAX_WHOLE_NODES`] crosses as it is.
pub const MAX_WHOLE_ITEMS: u32 = 300;

/// A collection sent whole has fewer nodes than this.
pub const MAX_WHOLE_NODES: u32 = 1_000;

/// The most nodes the items of one excerpt take. A row of more goes in no
/// excerpt.
pub const MAX_EXCERPT_NODES: u32 = 1_000;

/// The most items one excerpt holds: the host's cap of a collection.
pub const MAX_EXCERPT_ITEMS: u32 = crate::limits::MAX_LIST_ITEMS as u32;

/// How many items an excerpt holds when the host asked for none.
pub const DEFAULT_COUNT: u32 = 50;

/// What the host asks of one collection, named by its key path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcerptAsk {
    pub key_path: String,
    /// The first item the host wants, counted over the whole collection.
    pub start: u32,
    /// How many items from there; at most [`MAX_EXCERPT_ITEMS`] are sent.
    pub count: u32,
    /// The key the host has selected in the collection: on opening, the
    /// key it remembered for the view.
    pub selected: Option<Key>,
    /// The items on screen, which the caller sends the images of first.
    pub visible: Option<Range<u32>>,
}

impl ExcerptAsk {
    /// The ask of a collection the host has not asked about: the first
    /// items from the top.
    pub fn default_for(key_path: impl Into<String>) -> Self {
        ExcerptAsk {
            key_path: key_path.into(),
            start: 0,
            count: DEFAULT_COUNT,
            selected: None,
            visible: None,
        }
    }
}

/// What the host asks of one call of `view`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asks {
    /// One ask per collection the host asked about.
    pub excerpts: Vec<ExcerptAsk>,
    /// The target of a `select` effect of this call. The collection it
    /// names, or without a name the first in tree order that holds its key,
    /// centres its excerpt on it.
    pub select: Option<crate::SelectTarget>,
    /// The query changed in this call: every excerpt starts at the top and
    /// the host's selected keys no longer count.
    pub query_changed: bool,
    /// The view opens: an excerpt centres on its ask's `selected`, the key
    /// the host remembered, or starts at `start` without one.
    pub opening: bool,
}

impl Asks {
    fn ask(&self, key_path: &str) -> ExcerptAsk {
        self.excerpts
            .iter()
            .find(|ask| ask.key_path == key_path)
            .cloned()
            .unwrap_or_else(|| ExcerptAsk::default_for(key_path))
    }
}

/// One collection as a cut left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutCollection {
    pub key_path: String,
    /// The items of the whole collection.
    pub total: u32,
    /// The index of the first item sent.
    pub offset: u32,
    /// The items sent.
    pub sent: u32,
    /// Cut to an excerpt rather than sent whole.
    pub excerpted: bool,
    /// The nodes of the items sent.
    pub row_nodes: usize,
    /// The first item the excerpt wanted takes more nodes than its budget
    /// alone, so no item went.
    pub starved: Option<Starved>,
    /// How many points the whole collection is high, as the host reckons
    /// it; the host refuses more than [`MAX_COLLECTION_POINTS`].
    pub points: u64,
}

/// An excerpt that sent nothing: the nodes of the item it wanted first
/// and the budget they did not fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Starved {
    pub row_nodes: usize,
    pub budget: u32,
}

/// An image the cut tree shows by key, which the caller sends the bytes
/// of: in item `row.1` of collection `row.0` (an index into
/// [`Cut::collections`]), or outside every item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageUse {
    pub key: Key,
    pub row: Option<(usize, u32)>,
}

/// What a cut left: the tree's nodes, its collections in tree order and
/// the images it shows by key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cut {
    pub nodes: usize,
    pub collections: Vec<CutCollection>,
    pub images: Vec<ImageUse>,
}

/// Cuts every collection of `tree` too long to send whole to the excerpt
/// `asks` names for it, keeping each excerpt's items within `node_budget`
/// nodes, and reports what it left.
pub fn cut<A>(tree: &mut Primitive<A>, asks: &Asks, node_budget: u32) -> Cut {
    let mut walk = Walk {
        asks,
        node_budget,
        select_taken: false,
        cut: Cut::default(),
    };
    walk.node(tree, "", None);
    walk.cut.nodes = tree.node_count();
    walk.cut
}

/// Keeps the first `cap` of `starts`, the sections of a collection by where
/// they start. A section runs from its start to the next one's, so the
/// items of the dropped ones join the last section kept. Returns how many
/// went.
pub fn merge_sections<T>(starts: &mut Vec<T>, cap: usize) -> usize {
    let over = starts.len().saturating_sub(cap);
    starts.truncate(cap);
    over
}

/// A view's tree written for the host, with what its cut left.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub tree: TreeJson,
    pub cut: Cut,
}

impl Rendered {
    /// What the author of the view `view` needs to hear about the tree, for
    /// the caller's log: a tree over the host's node cap, which the host
    /// refuses; an excerpt whose first item alone is over its node budget,
    /// which sends nothing; a collection higher than the host scrolls,
    /// which the host refuses.
    pub fn warnings(&self, view: &str) -> Vec<String> {
        let mut warnings = Vec::new();
        if self.cut.nodes > MAX_TREE_NODES {
            warnings.push(format!(
                "The tree of the view {view} has {} nodes, over the {MAX_TREE_NODES} the host takes; the host refuses it",
                self.cut.nodes
            ));
        }
        for collection in &self.cut.collections {
            if let Some(starved) = collection.starved {
                warnings.push(format!(
                    "The list or grid {:?} of the view {view} sends no item: item {} has {} nodes, over the excerpt's budget of {}; a row must stay under it",
                    collection.key_path, collection.offset, starved.row_nodes, starved.budget
                ));
            }
            if collection.points > u64::from(MAX_COLLECTION_POINTS) {
                warnings.push(format!(
                    "The list or grid {:?} of the view {view} is {} points high, over the {MAX_COLLECTION_POINTS} the host scrolls; the host refuses it",
                    collection.key_path, collection.points
                ));
            }
        }
        warnings
    }
}

/// Cuts `tree` by `asks` and writes it, its messages turned into command
/// strings by `messages`. Each excerpt takes up to [`MAX_EXCERPT_NODES`]. A
/// tree that still holds more than the host's [`MAX_TREE_NODES`] goes as it
/// is, and [`Rendered::warnings`] names its node count: the host refuses
/// it, and the view has to show less beside its collections.
pub fn render<M>(
    mut tree: Primitive<M>,
    asks: &Asks,
    messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<Rendered, EncodeError> {
    let cut = cut(&mut tree, asks, MAX_EXCERPT_NODES);
    Ok(Rendered {
        tree: encode_tree(&tree, messages)?,
        cut,
    })
}

// =========================================================
// The walk
// =========================================================

struct Walk<'a> {
    asks: &'a Asks,
    node_budget: u32,
    /// A collection has centred on the `select` key already.
    select_taken: bool,
    cut: Cut,
}

/// The rows of a list or the cells of a grid with what frames them, so
/// one cut serves both. Only a list has `sections`.
struct Items<'p, A> {
    rows: &'p mut RowSource<Primitive<A>>,
    sections: Option<&'p mut Vec<Section>>,
    total: &'p mut Option<u32>,
    offset: &'p mut u32,
    /// How many points the whole collection is high, reckoned before the
    /// cut.
    points: f64,
}

impl Walk<'_> {
    /// Walks `node`, whose parent's key path is `parent_keys`, inside item
    /// `row` of a collection or outside every one.
    fn node<A>(&mut self, node: &mut Primitive<A>, parent_keys: &str, row: Option<(usize, u32)>) {
        let keys = path::key_path_child(parent_keys, path::key_of(node));
        match node {
            Primitive::Div(props) => {
                for child in &mut props.children {
                    self.node(child, &keys, row);
                }
            }
            Primitive::VirtualList(props) => {
                let points = props.content_points();
                let items = Items {
                    rows: &mut props.rows,
                    sections: Some(&mut props.sections),
                    total: &mut props.total,
                    offset: &mut props.offset,
                    points,
                };
                self.collection(items, &keys);
                self.node(&mut props.placeholder, &keys, None);
            }
            Primitive::VirtualGrid(props) => {
                let points = props.content_points();
                let items = Items {
                    rows: &mut props.cells,
                    sections: None,
                    total: &mut props.total,
                    offset: &mut props.offset,
                    points,
                };
                self.collection(items, &keys);
                self.node(&mut props.placeholder, &keys, None);
            }
            Primitive::Actionable(props) => self.node(&mut props.child, &keys, row),
            Primitive::Tabgroup(props) => self.node(&mut props.child, &keys, row),
            Primitive::Overlay(props) => self.node(&mut props.child, &keys, row),
            Primitive::Animate(props) => self.node(&mut props.child, &keys, row),
            Primitive::Image(props) => {
                if let ImageSource::Key(key) = &props.source {
                    self.cut.images.push(ImageUse {
                        key: key.clone(),
                        row,
                    });
                }
            }
            Primitive::Text(_)
            | Primitive::Time(_)
            | Primitive::Icon(_)
            | Primitive::Markdown(_) => {}
        }
    }

    /// Cuts the collection at `key_path` to its excerpt, then walks the
    /// items it keeps, which may hold collections of their own.
    fn collection<A>(&mut self, items: Items<'_, A>, key_path: &str) {
        let total = u32::try_from(items.rows.len()).unwrap_or(u32::MAX);
        // A collection short enough to go whole needs the nodes of all its
        // items, so a source that short builds them all.
        let all_nodes = (total <= MAX_WHOLE_ITEMS).then(|| {
            if items.rows.is_source() {
                *items.rows = std::mem::take(items.rows).into_rows().into();
            }
            items
                .rows
                .built()
                .iter()
                .map(Primitive::node_count)
                .sum::<usize>()
        });
        let whole = all_nodes.is_some_and(|nodes| nodes < MAX_WHOLE_NODES as usize);
        let rows = std::mem::take(items.rows);
        let (start, mut kept, row_nodes, starved) = match all_nodes {
            Some(nodes) if whole => (0, rows.into_rows(), nodes, None),
            _ => self.excerpt(rows, total, &self.asks.ask(key_path)),
        };

        if let Some(sections) = items.sections {
            merge_sections(sections, MAX_SECTIONS);
        }
        if whole {
            *items.total = None;
            *items.offset = 0;
        } else {
            *items.total = Some(total);
            *items.offset = start;
        }

        let index = self.cut.collections.len();
        self.cut.collections.push(CutCollection {
            key_path: key_path.to_owned(),
            total,
            offset: start,
            sent: u32::try_from(kept.len()).unwrap_or(u32::MAX),
            excerpted: !whole,
            row_nodes,
            starved,
            points: items.points.ceil() as u64,
        });
        for (place, row) in kept.iter_mut().enumerate() {
            let item = start.saturating_add(u32::try_from(place).unwrap_or(u32::MAX));
            self.node(row, key_path, Some((index, item)));
        }
        *items.rows = kept.into();
    }

    /// The excerpt `ask` names of `rows`, a collection of `total` items too
    /// long to go whole: the index of its first item, its items, their
    /// nodes, and whether the first item alone was over the budget.
    fn excerpt<A>(
        &mut self,
        rows: RowSource<Primitive<A>>,
        total: u32,
        ask: &ExcerptAsk,
    ) -> (u32, Vec<Primitive<A>>, usize, Option<Starved>) {
        let count = ask.count.min(MAX_EXCERPT_ITEMS);
        let centred = |index: u32| index.saturating_sub(count / 2);
        // A source builds rows to find a key, so a key is looked up only
        // where the start goes by it.
        let find = |key: &str| {
            rows.find(|row| path::key_of(row) == Some(key))
                .and_then(|index| u32::try_from(index).ok())
        };
        let select = match (&self.asks.select, self.select_taken) {
            (Some(target), false)
                if target
                    .stop_key_path
                    .as_deref()
                    .is_none_or(|stop| stop == ask.key_path) =>
            {
                find(&target.key)
            }
            _ => None,
        };
        if select.is_some() {
            self.select_taken = true;
        }
        let wanted = match (select, self.asks.query_changed, self.asks.opening) {
            (Some(index), _, _) => centred(index),
            (None, true, _) => 0,
            (None, false, true) => ask
                .selected
                .as_deref()
                .and_then(find)
                .map_or(ask.start, centred),
            (None, false, false) => ask.start,
        };

        // The node budget goes by the nodes of each item, and a source
        // tells them only by building the item. So the cut asks the
        // collection once for the most the excerpt can send, `count` items
        // from `wanted`, and measures what it got.
        //
        // An excerpt that would run past the end asks for the last `count`
        // items instead and moves back to end there, by as many items as it
        // can hold: at most `count`, and only those the node budget takes,
        // counted from the back. Moving back by `count` alone would leave
        // the last items out whenever the budget holds fewer.
        let from = wanted.min(total.saturating_sub(count));
        let to = from.saturating_add(count).min(total);
        let mut window = rows.into_range(from as usize..to as usize);
        let start = if wanted > from {
            let last = self.items_to_the_end(&window, count);
            let start = wanted.min(total.saturating_sub(last));
            window.drain(..((start - from) as usize).min(window.len()));
            start
        } else {
            wanted
        };

        // The excerpt's items, as many as fit the node budget from its
        // start.
        let mut used = 0usize;
        let mut fit = 0;
        for row in &window {
            let cost = row.node_count();
            if used + cost > self.node_budget as usize {
                break;
            }
            used += cost;
            fit += 1;
        }
        // No item is forced into the excerpt: the host would refuse a tree
        // that a row over the budget pushes over its node cap.
        let starved = match window.first() {
            Some(first) if fit == 0 => Some(Starved {
                row_nodes: first.node_count(),
                budget: self.node_budget,
            }),
            _ => None,
        };
        window.truncate(fit);
        (start, window, used, starved)
    }

    /// How many of the last of `rows` one excerpt holds: at most `count`,
    /// and no more than fit the node budget together.
    fn items_to_the_end<A>(&self, rows: &[Primitive<A>], count: u32) -> u32 {
        let mut used = 0usize;
        let mut fit = 0u32;
        for row in rows.iter().rev() {
            let cost = row.node_count();
            if fit == count || used + cost > self.node_budget as usize {
                break;
            }
            used += cost;
            fit += 1;
        }
        fit
    }
}

#[cfg(test)]
#[path = "excerpt_tests.rs"]
mod tests;
