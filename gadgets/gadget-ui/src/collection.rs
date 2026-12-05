// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The builders of the nodes only a view has: the collection the user
//! moves through, its empty state, and the status line.

use crate::filter::MatcherFilter;
use crate::inline::Inline;
use crate::item::Item;
use crate::node::{CollectionNode, EmptyNode, Kind, Node, SectionStart, StatusNode};
use crate::ui::Key;
use crate::{Action, Icon};

/// A list of items, see [`list`].
#[derive(Debug, Clone, PartialEq)]
pub struct Collection<M> {
    key: Option<String>,
    node: CollectionNode<M>,
}

/// A list whose items are rows, named `label` for a screen reader.
pub fn list<M>(label: impl Into<String>) -> Collection<M> {
    Collection {
        key: None,
        node: CollectionNode {
            label: label.into(),
            items: Vec::new(),
            sections: Vec::new(),
            empty: None,
            empty_action: None,
            initial: None,
            matcher: None,
            loading: false,
        },
    }
}

impl<M> Collection<M> {
    common_methods!();

    /// Add one item after the ones added so far.
    pub fn item(mut self, item: Item<M>) -> Self {
        self.node.items.push(item);
        self
    }

    /// Add an item for each element, in order. `key` gives an element's
    /// item key without building the item, so a list too long to send
    /// whole can find the selected element; `build` makes the item.
    pub fn items<T>(
        mut self,
        elements: &[T],
        _key: impl Fn(&T) -> &str,
        build: impl Fn(&T) -> Item<M>,
    ) -> Self {
        self.node.items.extend(elements.iter().map(build));
        self
    }

    /// Start a section titled `title` that holds an item for each element,
    /// as [`Collection::items`] builds them.
    pub fn section<T>(
        mut self,
        title: impl Into<String>,
        elements: &[T],
        key: impl Fn(&T) -> &str,
        build: impl Fn(&T) -> Item<M>,
    ) -> Self {
        self.node.sections.push(SectionStart {
            title: title.into(),
            first: self.node.items.len(),
        });
        self.items(elements, key, build)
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
}

impl<M> From<Collection<M>> for Node<M> {
    fn from(collection: Collection<M>) -> Self {
        Node::new(collection.key, Kind::Collection(collection.node))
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
