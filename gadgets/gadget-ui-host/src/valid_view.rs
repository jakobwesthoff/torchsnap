// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's tree that passed the validator, laid out as the host draws
//! it: the display nodes above, the inline, the collection, the display
//! nodes below.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use crate::valid::{ValidInline, ValidItem, ValidNode};
use torchsnap_gadget_ui::Action;
use torchsnap_gadget_ui::filter::{Fields, Filtered, MatchFields, filter_items};
use torchsnap_gadget_ui::geometry::CollectionLayout;
use torchsnap_gadget_ui::model::Share;

/// A view that passed the validator. Only this crate builds one, so the
/// inline stands before the collection, there is at most one of each and
/// at most one status line.
///
/// ```compile_fail,E0451
/// // The fields are private, so no code outside the crate can put two
/// // valid lists into one view.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::ui;
/// let _forged = model::ValidView::<torchsnap_gadget_ui::Icon> {
///     header: Vec::new(),
///     inline: None,
///     between: Vec::new(),
///     collection: None,
///     footer: Vec::new(),
///     status: None,
///     split: None,
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidView<I> {
    pub(crate) header: Vec<ValidNode<I>>,
    pub(crate) inline: Option<ValidInline<I>>,
    pub(crate) between: Vec<ValidNode<I>>,
    pub(crate) collection: Option<ValidCollection<I>>,
    pub(crate) footer: Vec<ValidNode<I>>,
    pub(crate) status: Option<String>,
    pub(crate) split: Option<ValidSplit<I>>,
}

impl<I> ValidView<I> {
    /// The view's split, the last thing of the view. [`ValidSplit::above`]
    /// says which of the header nodes, the inline and the nodes between
    /// stand above it at their natural height across the whole width; the
    /// rest of them, the collection and the footer are its first pane, and
    /// [`ValidSplit::second`] says what stands beside them.
    pub fn split(&self) -> Option<&ValidSplit<I>> {
        self.split.as_ref()
    }

    /// The display nodes before the inline and the collection, in tree
    /// order. The vertical stacks that held the inline or the collection
    /// are taken apart; a view with neither is all header.
    pub fn header(&self) -> &[ValidNode<I>] {
        &self.header
    }

    pub fn inline(&self) -> Option<&ValidInline<I>> {
        self.inline.as_ref()
    }

    /// The display nodes between the inline and the collection; empty
    /// unless the view has both.
    pub fn between(&self) -> &[ValidNode<I>] {
        &self.between
    }

    pub fn collection(&self) -> Option<&ValidCollection<I>> {
        self.collection.as_ref()
    }

    /// The display nodes after the collection, or after the inline when
    /// the view has no collection.
    pub fn footer(&self) -> &[ValidNode<I>] {
        &self.footer
    }

    /// The text of the view's status line, which stands as a node in the
    /// header or the footer.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// The same view with every icon passed through `resolve`.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidView<J> {
        let nodes = |nodes: Vec<ValidNode<I>>, resolve: &mut _| {
            nodes
                .into_iter()
                .map(|node| node.map_icons(&mut *resolve))
                .collect()
        };
        ValidView {
            header: nodes(self.header, &mut *resolve),
            inline: self.inline.map(|inline| inline.map_icons(&mut *resolve)),
            between: nodes(self.between, &mut *resolve),
            collection: self
                .collection
                .map(|collection| collection.map_icons(&mut *resolve)),
            footer: nodes(self.footer, &mut *resolve),
            status: self.status,
            split: self.split.map(|split| ValidSplit {
                path: split.path,
                share: split.share,
                above: split.above,
                second: match split.second {
                    ValidPane::Detail(detail) => ValidPane::Detail(ValidDetail {
                        path: detail.path,
                        for_key: detail.for_key,
                        content: detail
                            .content
                            .map(|content| content.map_icons(&mut *resolve)),
                    }),
                    ValidPane::Content(node) => ValidPane::Content(node.map_icons(&mut *resolve)),
                },
            }),
        }
    }

    /// The same view with every highlight passed through `convert`, as
    /// [`ValidNode::map_highlights`] does.
    pub(crate) fn map_highlights(
        self,
        convert: &mut impl FnMut(&str, Vec<u32>) -> Vec<u32>,
    ) -> Self {
        let nodes = |nodes: Vec<ValidNode<I>>, convert: &mut _| {
            nodes
                .into_iter()
                .map(|node| node.map_highlights(&mut *convert))
                .collect()
        };
        ValidView {
            header: nodes(self.header, &mut *convert),
            inline: self
                .inline
                .map(|inline| inline.map_highlights(&mut *convert)),
            between: nodes(self.between, &mut *convert),
            collection: self.collection.map(|mut collection| {
                collection.items = collection
                    .items
                    .into_iter()
                    .map(|slot| match slot {
                        ValidSlot::Item(item) => {
                            ValidSlot::Item(Box::new(item.map_highlights(&mut *convert)))
                        }
                        ValidSlot::Inert => ValidSlot::Inert,
                    })
                    .collect();
                collection
            }),
            footer: nodes(self.footer, &mut *convert),
            status: self.status,
            split: self.split.map(|mut split| {
                split.second = match split.second {
                    ValidPane::Detail(mut detail) => {
                        detail.content = detail
                            .content
                            .map(|content| content.map_highlights(&mut *convert));
                        ValidPane::Detail(detail)
                    }
                    ValidPane::Content(node) => {
                        ValidPane::Content(node.map_highlights(&mut *convert))
                    }
                };
                split
            }),
        }
    }
}

/// Two panes side by side, below what stands above them.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidSplit<I> {
    pub(crate) path: String,
    pub(crate) share: Share,
    pub(crate) above: Above,
    pub(crate) second: ValidPane<I>,
}

/// What of a view stands above its split: the first `header` nodes of
/// [`ValidView::header`], the inline when `inline` is set, and the first
/// `between` nodes of [`ValidView::between`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Above {
    pub header: usize,
    pub inline: bool,
    pub between: usize,
}

impl<I> ValidSplit<I> {
    pub fn path(&self) -> &str {
        &self.path
    }

    /// How much of the width the first pane takes.
    pub fn share(&self) -> Share {
        self.share
    }

    /// What of the view stands above the split.
    pub fn above(&self) -> Above {
        self.above
    }

    pub fn second(&self) -> &ValidPane<I> {
        &self.second
    }
}

/// What stands in a split's second pane. Building one forges nothing:
/// its detail and its node come from the validator alone.
///
/// ```
/// // A host matches the panes and the slots by their variants.
/// use torchsnap_gadget_ui_host::model::{ValidPane, ValidSlot};
/// fn detail_key<I>(pane: &ValidPane<I>) -> Option<&str> {
///     match pane {
///         ValidPane::Detail(detail) => detail.for_key(),
///         _ => None,
///     }
/// }
/// fn is_inert<I>(slot: &ValidSlot<I>) -> bool {
///     matches!(slot, ValidSlot::Inert)
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ValidPane<I> {
    /// The detail of the collection's selected item.
    Detail(ValidDetail<I>),
    /// Display content of its own.
    Content(ValidNode<I>),
}

/// The detail of one item of the collection.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidDetail<I> {
    pub(crate) path: String,
    pub(crate) for_key: Option<String>,
    pub(crate) content: Option<ValidNode<I>>,
}

impl<I> ValidDetail<I> {
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The key of the item the content belongs to. The host shows the
    /// content only while that item is selected.
    pub fn for_key(&self) -> Option<&str> {
        self.for_key.as_deref()
    }

    /// `None` for the host's loading placeholder.
    pub fn content(&self) -> Option<&ValidNode<I>> {
        self.content.as_ref()
    }
}

/// Who filters a collection by the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Filter {
    /// The gadget reads the query and sends the items that match.
    Gadget,
    /// The gadget sends every item and the host filters with the model
    /// crate's matcher.
    Matcher,
}

/// One place of a collection's list. The gadget's items keep their
/// indices through the validator: an item it cannot use (no usable key,
/// a key taken by an earlier item or the inline, a blank title, a newer
/// level without a fallback, an action over the payload cap) stays as an
/// inert slot, which the host draws as a placeholder the user can select
/// but not act on. The item is boxed, so a list of mostly inert slots
/// stays small.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ValidSlot<I> {
    Item(Box<ValidItem<I>>),
    Inert,
}

impl<I> ValidSlot<I> {
    /// The item, or `None` for an inert slot.
    pub fn item(&self) -> Option<&ValidItem<I>> {
        match self {
            ValidSlot::Item(item) => Some(item),
            ValidSlot::Inert => None,
        }
    }

    pub(crate) fn item_mut(&mut self) -> Option<&mut ValidItem<I>> {
        match self {
            ValidSlot::Item(item) => Some(item),
            ValidSlot::Inert => None,
        }
    }

    fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidSlot<J> {
        match self {
            ValidSlot::Item(item) => ValidSlot::Item(Box::new(item.map_icons(resolve))),
            ValidSlot::Inert => ValidSlot::Inert,
        }
    }
}

/// An inert slot never matches a query.
impl<I> MatchFields for ValidSlot<I> {
    fn match_fields(&self) -> Option<Fields<'_>> {
        self.item().and_then(MatchFields::match_fields)
    }
}

/// The one list of a view, as the validator passed it.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidCollection<I> {
    pub(crate) path: String,
    pub(crate) label: String,
    pub(crate) items: Vec<ValidSlot<I>>,
    pub(crate) total: u32,
    pub(crate) offset: u32,
    pub(crate) sections: Vec<SectionRun>,
    pub(crate) empty: Option<ValidEmpty<I>>,
    pub(crate) initial: Option<String>,
    pub(crate) initial_index: Option<u32>,
    pub(crate) selected_index: Option<u32>,
    pub(crate) select_index: Option<u32>,
    pub(crate) filter: Filter,
    pub(crate) loading: bool,
    pub(crate) layout: CollectionLayout,
    pub(crate) matcher_applied: bool,
    pub(crate) no_matches: bool,
}

impl<I> ValidCollection<I> {
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What a screen reader names the list by. Never blank.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// At most 512 slots in the gadget's order, the first of them at
    /// [`ValidCollection::offset`] of the whole list. No two items share a
    /// key, and none has the inline's key.
    pub fn items(&self) -> &[ValidSlot<I>] {
        &self.items
    }

    /// How many items the whole list holds.
    pub fn total(&self) -> u32 {
        self.total
    }

    /// The index of the first of [`ValidCollection::items`] in the whole
    /// list.
    pub fn offset(&self) -> u32 {
        self.offset
    }

    /// Whether the tree holds the whole list.
    pub fn is_whole(&self) -> bool {
        self.offset == 0 && self.items.len() == self.total as usize
    }

    /// The index of the key the host has selected, as the gadget found it.
    pub fn selected_index(&self) -> Option<u32> {
        self.selected_index
    }

    /// The index of the key of the `select` effect of the call that sent
    /// the tree.
    pub fn select_index(&self) -> Option<u32> {
        self.select_index
    }

    /// The index of the item selected when the view opens or the query
    /// changes, which the window may not hold.
    pub fn initial_index(&self) -> Option<u32> {
        self.initial_index
    }

    /// Rows of one height class, or a grid of cells.
    pub fn layout(&self) -> CollectionLayout {
        self.layout
    }

    /// The gadget's side filtered the list by the query with the matcher,
    /// so the items are the matches and carry its highlights.
    pub fn matcher_applied(&self) -> bool {
        self.matcher_applied
    }

    /// The query left no item of a list that had some; the host shows its
    /// own "No matches" in the place of the empty state.
    pub fn no_matches(&self) -> bool {
        self.no_matches
    }

    /// The whole list's items as runs, in order, covering every index of
    /// the list once, held or not. Items before the first titled section
    /// form an untitled run; a list without sections is one untitled run.
    /// No run is empty.
    pub fn sections(&self) -> &[SectionRun] {
        &self.sections
    }

    pub fn empty(&self) -> Option<&ValidEmpty<I>> {
        self.empty.as_ref()
    }

    /// The path the empty state's action is addressed by. It ends in
    /// `#empty`, which no item's path can, since a key's `#` is escaped.
    pub fn empty_path(&self) -> String {
        if self.path == "/" {
            "/#empty".to_owned()
        } else {
            format!("{}/#empty", self.path)
        }
    }

    /// The key of an item of the list, when the gadget named one.
    pub fn initial(&self) -> Option<&str> {
        self.initial.as_deref()
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidCollection<J> {
        ValidCollection {
            path: self.path,
            label: self.label,
            items: self
                .items
                .into_iter()
                .map(|slot| slot.map_icons(&mut *resolve))
                .collect(),
            total: self.total,
            offset: self.offset,
            sections: self.sections,
            empty: self.empty.map(|empty| ValidEmpty {
                title: empty.title,
                description: empty.description,
                icon: empty.icon.and_then(&mut *resolve),
                action: empty.action,
            }),
            initial: self.initial,
            initial_index: self.initial_index,
            selected_index: self.selected_index,
            select_index: self.select_index,
            filter: self.filter,
            loading: self.loading,
            layout: self.layout,
            matcher_applied: self.matcher_applied,
            no_matches: self.no_matches,
        }
    }
}

impl<I> ValidCollection<I> {
    /// The ranges of item indices the sections hold, in order.
    pub fn section_ranges(&self) -> Vec<Range<usize>> {
        self.sections.iter().map(SectionRun::items).collect()
    }
}

impl<I> ValidCollection<I> {
    /// What the host shows of a matcher list for `query`; `None` for a
    /// list the gadget filters itself, for a window, since the host holds
    /// only part of the list, and for a list the matcher filtered already.
    pub fn filter_by(&self, query: &str) -> Option<Filtered> {
        (self.filter == Filter::Matcher && self.is_whole() && !self.matcher_applied)
            .then(|| filter_items(&self.section_ranges(), &self.items, query))
    }
}

/// One run of a collection's items, under a section title or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionRun {
    pub(crate) title: Option<String>,
    pub(crate) items: Range<usize>,
}

impl SectionRun {
    /// `None` for the untitled run before the first section.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Indices into the whole list. Subtract [`ValidCollection::offset`]
    /// for an index into [`ValidCollection::items`].
    pub fn items(&self) -> Range<usize> {
        self.items.clone()
    }
}

/// What a collection shows while it has no item. It is a stop of the
/// selection with or without an action.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidEmpty<I> {
    pub(crate) title: String,
    pub(crate) description: Option<String>,
    pub(crate) icon: Option<I>,
    pub(crate) action: Option<Action<String>>,
}

impl<I> ValidEmpty<I> {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn icon(&self) -> Option<&I> {
        self.icon.as_ref()
    }

    /// The Enter action, with a label that is never blank.
    pub fn action(&self) -> Option<&Action<String>> {
        self.action.as_ref()
    }

    /// A digest of what the user reads and runs on the empty state, as
    /// [`ValidItem::fingerprint`] is for a row.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.title.hash(&mut hasher);
        self.description.hash(&mut hasher);
        if let Some(action) = &self.action {
            action.label.hash(&mut hasher);
            action.command.hash(&mut hasher);
            action.destructive.hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// The matcher reads the title, subtitle and keywords the validator
/// cleaned, so its highlights point into the text the host shows.
impl<I> MatchFields for ValidItem<I> {
    fn match_fields(&self) -> Option<Fields<'_>> {
        Some(Fields {
            title: self.title(),
            subtitle: self.subtitle(),
            keywords: self.keywords(),
        })
    }
}
