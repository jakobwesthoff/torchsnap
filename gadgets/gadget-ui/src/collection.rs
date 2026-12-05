// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The builders of the nodes only a view has: the collection the user
//! moves through, its empty state, and the status line.

use std::fmt;

use crate::filter::MatcherFilter;
use crate::geometry::RowSize;
use crate::inline::Inline;
use crate::item::Item;
use crate::node::{CollectionNode, EmptyNode, Kind, Node, SectionStart, StatusNode};
use crate::ui::Key;
use crate::window::{self, WindowRequest};
use crate::{Action, Icon};

/// The most sections one collection sends. Sections after the last of
/// them join it, so a list never loses an item to the cap.
pub const MAX_SECTIONS: usize = 4_096;

/// A list of items, see [`list`]. It borrows the slices its items come
/// from and builds the items only when it turns into a node, then only
/// those of the window the host asked for.
pub struct Collection<'a, M> {
    key: Option<String>,
    /// Everything but the items, which `parts` describe.
    node: CollectionNode<M>,
    parts: Vec<Part<'a, M>>,
    /// The index of each part's first item, filled when the list turns
    /// into a node, so finding an item's part is a binary search.
    firsts: Vec<u32>,
}

/// A run of the list's items: one built item, or a slice the items are
/// built from on demand. The item is boxed, as most lists are made of a
/// few slices.
enum Part<'a, M> {
    One(Option<Box<Item<M>>>),
    Many(Source<'a, M>),
}

struct Source<'a, M> {
    len: u32,
    key: Box<dyn Fn(usize) -> &'a str + 'a>,
    build: Box<dyn Fn(usize) -> Item<M> + 'a>,
}

impl<M> fmt::Debug for Collection<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Collection")
            .field("key", &self.key)
            .field("label", &self.node.label)
            .field("total", &self.total())
            .finish_non_exhaustive()
    }
}

/// A list whose items are rows, named `label` for a screen reader.
pub fn list<'a, M>(label: impl Into<String>) -> Collection<'a, M> {
    Collection {
        key: None,
        node: CollectionNode {
            label: label.into(),
            items: Vec::new(),
            total: 0,
            offset: 0,
            sections: Vec::new(),
            empty: None,
            empty_action: None,
            initial: None,
            initial_index: None,
            selected_index: None,
            select_index: None,
            matcher: None,
            loading: false,
            row_size: RowSize::Single,
        },
        parts: Vec::new(),
        firsts: Vec::new(),
    }
}

impl<'a, M> Collection<'a, M> {
    common_methods!();

    /// Add one item after the ones added so far.
    pub fn item(mut self, item: Item<M>) -> Self {
        self.parts.push(Part::One(Some(Box::new(item))));
        self
    }

    /// Add an item for each element, in order. `key` gives an element's
    /// item key without building the item, so a list too long to send
    /// whole can find the selected element; `build` makes the item. Both
    /// run when the list turns into a node, `build` only for the elements
    /// one tree carries.
    pub fn items<T: 'a>(
        mut self,
        elements: &'a [T],
        key: impl Fn(&T) -> &str + 'a,
        build: impl Fn(&T) -> Item<M> + 'a,
    ) -> Self {
        if !elements.is_empty() {
            self.parts.push(Part::Many(Source {
                len: u32::try_from(elements.len()).unwrap_or(u32::MAX),
                key: Box::new(move |index| key(&elements[index])),
                build: Box::new(move |index| build(&elements[index])),
            }));
        }
        self
    }

    /// Start a section titled `title` that holds an item for each element,
    /// as [`Collection::items`] builds them.
    pub fn section<T: 'a>(
        mut self,
        title: impl Into<String>,
        elements: &'a [T],
        key: impl Fn(&T) -> &str + 'a,
        build: impl Fn(&T) -> Item<M> + 'a,
    ) -> Self {
        let first = self.total() as usize;
        self.node.sections.push(SectionStart {
            title: title.into(),
            first,
        });
        self.items(elements, key, build)
    }

    /// The height class of the rows: a title with one, two or three
    /// subtitle lines. One line without it.
    pub fn rows(mut self, size: RowSize) -> Self {
        self.node.row_size = size;
        self
    }

    /// What shows while the list has no item.
    pub fn empty(mut self, empty: Empty) -> Self {
        self.node.empty = Some(empty.node);
        self
    }

    /// The Enter action of the empty state. It shows only with an empty
    /// state set through [`Collection::empty`].
    pub fn empty_action(mut self, label: impl Into<String>, message: M) -> Self {
        self.node.empty_action = Some(Action::labeled(label, message));
        self
    }

    /// The item selected when the view opens and when the query changes,
    /// unless an inline stands above the list.
    pub fn initial(mut self, key: impl Into<Key>) -> Self {
        self.node.initial = Some(key.into());
        self
    }

    /// Let the host filter the whole list by the query: it matches each
    /// item's title, subtitle and keywords, orders the matches inside each
    /// section and highlights them. Highlights the gadget set are dropped.
    /// Without it the gadget filters, reading the query in its `update`.
    pub fn filter_matcher(mut self) -> Self {
        self.node.matcher = Some(MatcherFilter::new());
        self
    }

    /// The host shows progress and keeps the items it shows.
    pub fn loading(mut self, loading: bool) -> Self {
        self.node.loading = loading;
        self
    }

    /// How many items the whole list holds.
    fn total(&self) -> u32 {
        self.parts
            .iter()
            .map(|part| match part {
                Part::One(_) => 1,
                Part::Many(source) => source.len,
            })
            .fold(0u32, u32::saturating_add)
    }

    // =========================================================
    // Turning into a node
    // =========================================================

    /// The part that holds item `index` and the index inside it.
    fn locate(&self, index: u32) -> (usize, usize) {
        let part = self.firsts.partition_point(|&first| first <= index) - 1;
        (part, (index - self.firsts[part]) as usize)
    }

    fn key_at(&self, index: u32) -> &str {
        let (part, inner) = self.locate(index);
        match &self.parts[part] {
            Part::One(item) => item.as_ref().map_or("", |item| item.key()),
            Part::Many(source) => (source.key)(inner),
        }
    }

    /// Build item `index`. A single item is moved out, so each index is
    /// built at most once per conversion.
    fn build_at(&mut self, index: u32) -> Item<M> {
        let (part, inner) = self.locate(index);
        match &mut self.parts[part] {
            Part::One(item) => *item.take().expect("each item is built once"),
            Part::Many(source) => (source.build)(inner),
        }
    }

    fn find(&self, key: Option<&str>) -> Option<u32> {
        window::find_key(key?, self.total(), |index| self.key_at(index))
    }

    /// The collection one tree carries under `request`: the whole list
    /// when it is small (at most [`window::WHOLE_ITEMS`] items under
    /// [`window::WHOLE_NODES`] nodes), else the window the request names,
    /// at most [`window::WINDOW_ITEMS`] items whose nodes stay within the
    /// request's budget.
    fn finish(mut self, request: WindowRequest) -> CollectionNode<M> {
        let total = self.total();
        let mut first = 0u32;
        self.firsts = self
            .parts
            .iter()
            .map(|part| {
                let this = first;
                first = first.saturating_add(match part {
                    Part::One(_) => 1,
                    Part::Many(source) => source.len,
                });
                this
            })
            .collect();
        let select_index = self.find(request.select.as_deref());
        let selected_index = match request.query_changed {
            true => None,
            false => self.find(request.selected.as_deref()),
        };
        let initial_index = self.find(self.node.initial.as_deref());

        // A small list is built whole first; when its nodes stay under the
        // budget it goes whole, else the window takes its items from the
        // ones already built.
        let mut built = Vec::new();
        if total <= window::WHOLE_ITEMS {
            built = (0..total).map(|index| self.build_at(index)).collect();
            if built.iter().map(nodes_of).sum::<u32>() < window::WHOLE_NODES {
                let mut node = self.node;
                node.items = built;
                node.total = total;
                node.initial_index = initial_index;
                node.selected_index = selected_index;
                node.select_index = select_index;
                node.sections.truncate(MAX_SECTIONS);
                return node;
            }
        }

        // The window starts at the `select` effect's key, the top after a
        // new query, the remembered key on open, or where the host asked.
        let count = request.count.min(window::WINDOW_ITEMS);
        let centred = |index: u32| index.saturating_sub(count / 2);
        let wanted = match (select_index, request.query_changed, request.opening) {
            (Some(index), _, _) => centred(index),
            (None, true, _) => 0,
            (None, false, true) => selected_index.map_or(0, centred),
            (None, false, false) => request.start,
        };
        let start = wanted.min(total.saturating_sub(count));
        let end = start.saturating_add(count).min(total);

        let mut items = Vec::new();
        let mut nodes = 0u32;
        let mut built = built.into_iter().skip(start as usize);
        for index in start..end {
            let item = match built.next() {
                Some(item) => item,
                None => self.build_at(index),
            };
            let cost = nodes_of(&item);
            if nodes + cost > request.node_budget {
                break;
            }
            nodes += cost;
            items.push(item);
        }

        let mut node = self.node;
        node.items = items;
        node.total = total;
        node.offset = start;
        // The key travels as an index only, since the window may not hold
        // the item it names.
        node.initial = None;
        node.initial_index = initial_index;
        node.selected_index = selected_index;
        node.select_index = select_index;
        node.sections.truncate(MAX_SECTIONS);
        node
    }
}

/// The nodes an item takes on the wire: its own and one per accessory.
fn nodes_of<M>(item: &Item<M>) -> u32 {
    1 + item.accessory_list().len() as u32
}

impl<M> From<Collection<'_, M>> for Node<M> {
    fn from(collection: Collection<'_, M>) -> Self {
        let key = collection.key.clone();
        let node = collection.finish(window::current());
        Node::new(key, Kind::Collection(node))
    }
}

/// A title in the place of content that is not there, see [`empty`].
#[derive(Debug, Clone, PartialEq)]
pub struct Empty {
    key: Option<String>,
    node: EmptyNode,
}

pub fn empty(title: impl Into<String>) -> Empty {
    Empty {
        key: None,
        node: EmptyNode {
            title: title.into(),
            description: None,
            icon: None,
        },
    }
}

impl Empty {
    common_methods!();

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.node.description = Some(description.into());
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.node.icon = Some(icon);
        self
    }
}

impl<M> From<Empty> for Node<M> {
    fn from(empty: Empty) -> Self {
        Node::new(empty.key, Kind::Empty(empty.node))
    }
}

/// A view's status line, see [`status`].
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    key: Option<String>,
    text: String,
}

/// One caption line where it stands, which the host announces to a screen
/// reader when its text changes. A view has at most one.
pub fn status(text: impl Into<String>) -> Status {
    Status {
        key: None,
        text: text.into(),
    }
}

impl Status {
    common_methods!();
}

impl<M> From<Status> for Node<M> {
    fn from(status: Status) -> Self {
        Node::new(status.key, Kind::Status(StatusNode { text: status.text }))
    }
}

/// An inline stands in a view above its collection, as the first stop of
/// the selection.
impl<M> From<Inline<M>> for Node<M> {
    fn from(inline: Inline<M>) -> Self {
        Node::new(
            Some(inline.key().to_owned()),
            Kind::Inline(Box::new(inline)),
        )
    }
}
