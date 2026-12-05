// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The builders of the nodes only a view has: the collection the user
//! moves through, its empty state, and the status line.

use std::borrow::Cow;
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::marker::PhantomData;
use std::ops::Range;
use std::sync::Arc;

#[cfg(test)]
use crate::filter::MatcherFn;
use crate::filter::{MatchText, MatcherFilter};
use crate::geometry::{Aspect, CellSize, CollectionLayout, RowSize};
use crate::inline::Inline;
use crate::item::Item;
use crate::node::{CollectionNode, EmptyNode, Kind, Node, SectionStart, StatusNode};
use crate::window::{self, WindowRequest};
use torchsnap_ui_kit::Key;
use torchsnap_ui_kit::text::is_blank;
use torchsnap_ui_kit::{Action, Icon};

/// The most sections one collection sends, the host's cap. Sections after
/// the last of them join it, so a list never loses an item to the cap.
pub const MAX_SECTIONS: usize = crate::limits::SECTIONS;

/// Keeps the first `cap` of `starts`, the sections of a list by where
/// they start. A section is its start up to the next one's, so the items of
/// the dropped ones join the last section kept. Returns how many went. The
/// SDK applies it before it sends a list and the host's validator again.
pub fn merge_sections<T>(starts: &mut Vec<T>, cap: usize) -> usize {
    let over = starts.len().saturating_sub(cap);
    starts.truncate(cap);
    over
}

/// A list of items, see [`list`] and [`grid`]. It borrows the slices its
/// items come from and builds the items only when it turns into a node,
/// then only those of the window the host asked for, which it knows only
/// inside [`View::view`](crate::View::view): turn it into a node there. `L` says whether its
/// items are rows or cells, so a method of one layout is missing on the
/// other.
///
/// ```compile_fail
/// // Rows have a height class, cells a size class set by `grid`. `rows`
/// // is a method of `Collection<'_, M, Rows>` only, so a grid has none.
/// use torchsnap_gadget_ui::ui::{self, Aspect, CellSize, RowSize};
/// let _ = ui::grid::<()>("Emoji", CellSize::Small, Aspect::Square).rows(RowSize::Double);
/// ```
pub struct Collection<'a, M, L = Rows> {
    key: Option<String>,
    /// Everything but the items, which `parts` describe.
    node: CollectionNode<M>,
    parts: Vec<Part<'a, M>>,
    /// The index of each part's first item, filled when the list turns
    /// into a node, so finding an item's part is a binary search.
    firsts: Vec<u32>,
    /// The matches of a long matcher list, by their index among the
    /// parts, once the list is filtered: item `n` of the list is then
    /// `hits[n]`, built with its highlights.
    hits: Option<Arc<[window::Hit]>>,
    _layout: PhantomData<fn() -> L>,
}

/// The layout marker of a [`Collection`] whose items are rows.
#[derive(Debug)]
pub enum Rows {}

/// The layout marker of a [`Collection`] whose items are a grid's cells.
#[derive(Debug)]
pub enum Grid {}

/// A run of the list's items: one built item, or a slice the items are
/// built from on demand. The item is boxed, as most lists are made of a
/// few slices.
enum Part<'a, M> {
    One(Option<Box<Item<M>>>),
    Many(Source<'a, M>),
}

struct Source<'a, M> {
    len: u32,
    key: Box<dyn Fn(usize) -> Cow<'a, str> + 'a>,
    build: Box<dyn Fn(usize) -> Item<M> + 'a>,
}

impl<M, L> fmt::Debug for Collection<'_, M, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Collection")
            .field("key", &self.key)
            .field("label", &self.node.label)
            .field("total", &self.total())
            .finish_non_exhaustive()
    }
}

/// A list whose items are rows, named `label` for a screen reader.
pub fn list<'a, M>(label: impl Into<String>) -> Collection<'a, M, Rows> {
    collection(label, CollectionLayout::Rows(RowSize::Single))
}

/// A list whose items are cells of a grid, named `label` for a screen
/// reader. The host fits as many columns of at least `size`'s width as the
/// pane holds; `aspect` sets a cell's height from its width. Each item
/// shows its [`crate::ui::Cell`] and its title below the grid while it is
/// selected.
pub fn grid<'a, M>(
    label: impl Into<String>,
    size: CellSize,
    aspect: Aspect,
) -> Collection<'a, M, Grid> {
    collection(label, CollectionLayout::Grid(size, aspect))
}

fn collection<'a, M, L>(
    label: impl Into<String>,
    layout: CollectionLayout,
) -> Collection<'a, M, L> {
    Collection {
        key: None,
        node: CollectionNode {
            label: label.into(),
            items: Vec::new(),
            total: None,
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
            layout,
            matcher_applied: false,
            no_matches: false,
            unscoped: false,
        },
        parts: Vec::new(),
        firsts: Vec::new(),
        hits: None,
        _layout: PhantomData,
    }
}

impl<M> Collection<'_, M, Rows> {
    /// The height class of the rows: a title with one, two or three
    /// subtitle lines. One line without it.
    pub fn rows(mut self, size: RowSize) -> Self {
        self.node.layout = CollectionLayout::Rows(size);
        self
    }
}

impl<'a, M, L> Collection<'a, M, L> {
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
    /// one tree carries. A key borrowed from the element (`|note|
    /// note.id.as_str()`) costs no copy; one the element does not hold as
    /// text, such as a row id, is written out (`|row| row.id.to_string()`).
    pub fn items<T: 'a, K: Into<Cow<'a, str>>>(
        mut self,
        elements: &'a [T],
        key: impl Fn(&'a T) -> K + 'a,
        build: impl Fn(&T) -> Item<M> + 'a,
    ) -> Self {
        if !elements.is_empty() {
            self.parts.push(Part::Many(Source {
                len: u32::try_from(elements.len()).unwrap_or(u32::MAX),
                key: Box::new(move |index| key(&elements[index]).into()),
                build: Box::new(move |index| build(&elements[index])),
            }));
        }
        self
    }

    /// Start a section titled `title` that holds an item for each element,
    /// as [`Collection::items`] builds them.
    pub fn section<T: 'a, K: Into<Cow<'a, str>>>(
        mut self,
        title: impl Into<String>,
        elements: &'a [T],
        key: impl Fn(&'a T) -> K + 'a,
        build: impl Fn(&T) -> Item<M> + 'a,
    ) -> Self {
        let first = self.total();
        self.node.sections.push(SectionStart {
            title: title.into(),
            first,
        });
        self.items(elements, key, build)
    }

    /// What shows while the list has no item: an [`Empty`], or an
    /// [`EmptyState`] with the action Enter runs.
    pub fn empty(mut self, empty: impl Into<EmptyState<M>>) -> Self {
        let empty = empty.into();
        self.node.empty = Some(empty.empty.node);
        self.node.empty_action = empty.action;
        self
    }

    /// The item selected when the view opens and when the query changes,
    /// unless an inline stands above the list.
    pub fn initial(mut self, key: impl Into<Key>) -> Self {
        self.node.initial = Some(key.into());
        self
    }

    /// Filter the list by the query with the host's matcher: it matches
    /// each item's title, subtitle and keywords, orders the matches inside
    /// each section and highlights them. Highlights the gadget set are
    /// dropped. The host filters a list it holds whole; a list too long for
    /// that is filtered here, before its window is cut, so each window
    /// holds matches only. Without it the gadget filters, reading the query
    /// in its `update`.
    pub fn filter_matcher(mut self) -> Self {
        self.node.matcher = Some(MatcherFilter::new());
        self
    }

    /// [`Collection::filter_matcher`] with `matcher` in the host's place.
    #[cfg(test)]
    pub(crate) fn filter_matcher_with(mut self, matcher: MatcherFn) -> Self {
        self.node.matcher = Some(MatcherFilter::with(matcher));
        self
    }

    /// The host shows progress and keeps the items it shows.
    pub fn loading(mut self, loading: bool) -> Self {
        self.node.loading = loading;
        self
    }

    /// How many items the whole list holds.
    fn total(&self) -> u32 {
        if let Some(hits) = &self.hits {
            return hits.len() as u32;
        }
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

    fn key_at(&self, index: u32) -> Cow<'_, str> {
        let index = self
            .hits
            .as_ref()
            .map_or(index, |hits| hits[index as usize].source);
        self.source_key_at(index)
    }

    /// The key of item `index` among the parts, before any filter.
    fn source_key_at(&self, index: u32) -> Cow<'_, str> {
        let (part, inner) = self.locate(index);
        match &self.parts[part] {
            Part::One(item) => Cow::Borrowed(item.as_ref().map_or("", |item| item.key())),
            Part::Many(source) => (source.key)(inner),
        }
    }

    /// Build item `index`. A single item is moved out, so each index is
    /// built at most once per conversion.
    fn build_at(&mut self, index: u32) -> Item<M> {
        if let Some(hits) = self.hits.clone() {
            let hit = &hits[index as usize];
            return self
                .build_source(hit.source)
                .title_highlights(hit.title.clone())
                .subtitle_highlights(hit.subtitle.clone());
        }
        self.build_source(index)
    }

    /// Build item `index` among the parts, before any filter.
    fn build_source(&mut self, index: u32) -> Item<M> {
        let (part, inner) = self.locate(index);
        match &mut self.parts[part] {
            Part::One(item) => *item.take().expect("each item is built once"),
            Part::Many(source) => (source.build)(inner),
        }
    }

    fn find(&self, key: Option<&str>) -> Option<u32> {
        window::find_key(key?, self.total(), |index| self.key_at(index))
    }

    /// Note where each part starts, so finding an item's part is a binary
    /// search. Runs again whenever the parts change.
    fn index_parts(&mut self) {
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
    }

    /// Build every item now, so the list's nodes can be counted and its
    /// items moved without building one twice.
    fn materialise(&mut self) {
        // A filtered list maps its items onto the parts, so it always
        // turns into its matches.
        if self.hits.is_none() && self.parts.iter().all(|part| matches!(part, Part::One(_))) {
            return;
        }
        let items: Vec<Item<M>> = (0..self.total())
            .map(|index| self.build_at(index))
            .collect();
        self.set_items(items);
    }

    fn set_items(&mut self, items: Vec<Item<M>>) {
        self.hits = None;
        self.parts = items
            .into_iter()
            .map(|item| Part::One(Some(Box::new(item))))
            .collect();
        self.index_parts();
    }

    /// The nodes of the whole list; only for a list built whole.
    fn nodes(&self) -> u32 {
        self.parts
            .iter()
            .map(|part| match part {
                Part::One(Some(item)) => nodes_of(item),
                _ => 0,
            })
            .sum()
    }

    /// Whether the list goes whole: at most [`window::WHOLE_ITEMS`]
    /// items under [`window::WHOLE_NODES`] nodes. Builds a list that
    /// short, so its nodes can be counted.
    fn fits_whole(&mut self) -> bool {
        if self.total() > window::WHOLE_ITEMS {
            return false;
        }
        self.materialise();
        self.nodes() < window::WHOLE_NODES
    }

    /// Keep only the items that match `query`, best first inside each
    /// section, with the matcher's highlights in place of the gadget's.
    /// Sections without a match leave the table. A session's memo that
    /// holds this query over this list answers without building an item.
    fn filter(&mut self, matcher: MatcherFilter, query: &str) {
        let identity = self.identity();
        let filtered = match window::memo_for(query, identity) {
            // Nothing reached the view, so its texts are the ones matched.
            Some((filtered, true)) => filtered,
            // An event may have changed a text under an unchanged key.
            Some((filtered, false)) if self.texts() == filtered.texts => filtered,
            _ => {
                let filtered = self.run_matcher(matcher, query, identity);
                window::remember(filtered.clone());
                filtered
            }
        };
        self.node.sections = filtered.sections;
        self.node.matcher_applied = true;
        self.node.no_matches = filtered.no_matches;
        self.hits = Some(filtered.hits);
    }

    /// A hash over the list's keys and section table, which tells whether
    /// a memo's result still belongs to this list. Its items' texts are
    /// not read: a list that keeps its keys but changes a title meets an
    /// outdated memo until the query changes.
    fn identity(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.total().hash(&mut hasher);
        for section in &self.node.sections {
            section.first.hash(&mut hasher);
            section.title.hash(&mut hasher);
        }
        for index in 0..self.total() {
            self.source_key_at(index).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// A hash over the text the matcher reads of every item, as the gadget
    /// gave it: hashing the raw text costs a tenth of cleaning and
    /// matching it. Builds every item.
    fn texts(&mut self) -> u64 {
        self.materialise();
        let mut hasher = DefaultHasher::new();
        for part in &self.parts {
            if let Part::One(Some(item)) = part {
                item.title_text().hash(&mut hasher);
                item.subtitle_text().hash(&mut hasher);
                item.keyword_list().hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Build every item and run the matcher over their text.
    fn run_matcher(
        &mut self,
        matcher: MatcherFilter,
        query: &str,
        identity: u64,
    ) -> window::Filtered {
        let text_hash = self.texts();
        let texts: Vec<MatchText> = self
            .parts
            .iter()
            .map(|part| match part {
                Part::One(Some(item)) => MatchText::of(item),
                _ => unreachable!("a materialised list holds built items only"),
            })
            .collect();

        // The run before the first section has no title; each section runs
        // to the next one's first item.
        let total = texts.len();
        let mut bounds: Vec<usize> = vec![0];
        bounds.extend(
            self.node
                .sections
                .iter()
                .map(|section| section.first as usize),
        );
        bounds.push(total);
        let ranges: Vec<Range<usize>> = bounds.windows(2).map(|pair| pair[0]..pair[1]).collect();
        let found = matcher.filter(&ranges, &texts, query);

        let mut sections = Vec::new();
        let mut hits = Vec::new();
        for section in &found.sections {
            if section.section > 0 {
                sections.push(SectionStart {
                    title: self.node.sections[section.section - 1].title.clone(),
                    first: hits.len() as u32,
                });
            }
            for hit in &section.items {
                let text = &texts[hit.index];
                hits.push(window::Hit {
                    source: hit.index as u32,
                    title: crate::highlight::chars(&text.title, &hit.title_highlights),
                    subtitle: text
                        .subtitle
                        .as_deref()
                        .map(|subtitle| crate::highlight::chars(subtitle, &hit.subtitle_highlights))
                        .unwrap_or_default(),
                });
            }
        }
        window::Filtered {
            query: query.to_owned(),
            identity,
            texts: text_hash,
            hits: hits.into(),
            sections,
            no_matches: found.no_matches(),
        }
    }

    /// The collection one tree carries under `request`: the whole list
    /// when it is small, else the window the request names, at most
    /// [`window::WINDOW_ITEMS`] items whose nodes stay within the
    /// request's budget. A matcher list too long to go whole is filtered
    /// by the query first, since the host could filter only what it holds.
    fn finish(mut self, request: WindowRequest) -> CollectionNode<M> {
        self.index_parts();
        if let Some(matcher) = self.node.matcher
            && !is_blank(&request.query)
            && !self.fits_whole()
        {
            self.filter(matcher, &request.query);
        }

        let total = self.total();
        let select_index = self.find(request.select.as_deref());
        let selected_index = match request.query_changed {
            true => None,
            false => self.find(request.selected.as_deref()),
        };
        let initial_index = self.find(self.node.initial.as_deref());

        let whole = self.fits_whole();
        let (start, end) = if whole {
            (0, total)
        } else {
            // The window starts at the `select` effect's key, the top after
            // a new query, the remembered key on open, or where the host
            // asked, on open too when it remembered no key the list holds.
            let count = request.count.min(window::WINDOW_ITEMS);
            let centred = |index: u32| index.saturating_sub(count / 2);
            let wanted = match (select_index, request.query_changed, request.opening) {
                (Some(index), _, _) => centred(index),
                (None, true, _) => 0,
                (None, false, true) => selected_index.map_or(request.start, centred),
                (None, false, false) => request.start,
            };
            let start = wanted.min(total.saturating_sub(count));
            (start, start.saturating_add(count).min(total))
        };

        let mut items = Vec::new();
        let mut nodes = 0u32;
        for index in start..end {
            let item = self.build_at(index);
            let cost = nodes_of(&item);
            if !whole && nodes + cost > request.node_budget {
                break;
            }
            nodes += cost;
            items.push(item);
        }

        let mut node = self.node;
        node.items = items;
        node.total = Some(total);
        node.offset = start;
        // A window carries the initial key as an index only, since it may
        // not hold the item the key names.
        if !whole {
            node.initial = None;
        }
        node.initial_index = initial_index;
        node.selected_index = selected_index;
        node.select_index = select_index;
        merge_sections(&mut node.sections, MAX_SECTIONS);
        node
    }
}

/// The nodes an item takes on the wire: its own, one per accessory and
/// those of its cell.
fn nodes_of<M>(item: &Item<M>) -> u32 {
    let cell = item.cell_ref().map_or(0, |cell| tree_nodes(cell.content()));
    1 + item.accessory_list().len() as u32 + cell
}

fn tree_nodes<M>(node: &Node<M>) -> u32 {
    match node.kind() {
        Kind::Stack(stack) => 1 + stack.children.iter().map(tree_nodes).sum::<u32>(),
        Kind::Group(group) => 1 + group.children.iter().map(tree_nodes).sum::<u32>(),
        _ => 1,
    }
}

impl<M, L> From<Collection<'_, M, L>> for Node<M> {
    fn from(collection: Collection<'_, M, L>) -> Self {
        let key = collection.key.clone();
        let request = window::current();
        let scoped = request.is_some();
        let mut node = collection.finish(request.unwrap_or_default());
        node.unscoped = !scoped
            && (node.offset > 0 || (node.items.len() as u32) < node.total.unwrap_or_default());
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

impl Empty {
    /// The action Enter runs on the empty state of a list. An empty state
    /// with an action stands only in a list's [`Collection::empty`]: a
    /// display node has no stop for the key to reach it.
    ///
    /// ```compile_fail
    /// // An `EmptyState` is no node, so it cannot stand among display
    /// // nodes where Enter never reaches it.
    /// use torchsnap_gadget_ui::ui;
    /// use torchsnap_gadget_ui::model;
    /// let _: ui::Node<&str> = ui::empty("No notes").action("New Note", "new").into();
    /// ```
    pub fn action<M>(self, label: impl Into<String>, message: M) -> EmptyState<M> {
        EmptyState {
            empty: self,
            action: Some(Action::labeled(label, message)),
        }
    }
}

/// A list's empty state with the action Enter runs, see [`Empty::action`].
#[derive(Debug, Clone, PartialEq)]
pub struct EmptyState<M> {
    empty: Empty,
    action: Option<Action<M>>,
}

impl<M> EmptyState<M> {
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.empty = self.empty.description(description);
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.empty = self.empty.icon(icon);
        self
    }
}

impl<M> From<Empty> for EmptyState<M> {
    fn from(empty: Empty) -> Self {
        Self {
            empty,
            action: None,
        }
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
