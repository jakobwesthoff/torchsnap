// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The display tree a gadget draws with. Gadgets build it with the
//! functions in [`crate::ui`]; the fields stay open for the encoder and
//! the validator, which take it apart.

use std::marker::PhantomData;

use serde::{Deserialize, Serialize};

use crate::filter::MatcherFilter;
use crate::geometry::CollectionLayout;
use crate::inline::Inline;
use crate::item::Item;
use crate::panes::{Alt, ImageFit, ImageRef, Share};
use crate::ui::Key;
use crate::{Action, Icon};

/// How far apart the children of a stack sit.
///
/// The set grows, so a `match` over it outside this crate needs a wildcard
/// arm:
///
/// ```compile_fail
/// use torchsnap_gadget_ui::ui::Gap;
///
/// fn points(gap: Gap) -> u8 {
///     match gap {
///         Gap::None => 0,
///         Gap::Small => 4,
///         Gap::Medium => 8,
///         Gap::Large => 16,
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Gap {
    None,
    #[default]
    Small,
    Medium,
    Large,
}

impl Gap {
    /// The space in points.
    pub fn points(self) -> f32 {
        match self {
            Gap::None => 0.0,
            Gap::Small => 4.0,
            Gap::Medium => 8.0,
            Gap::Large => 16.0,
        }
    }
}

/// Where a stack's children line up on the cross axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    /// Each child takes the stack's whole cross-axis extent.
    Stretch,
}

/// The direction a stack lays its children out in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Axis {
    #[default]
    Vertical,
    Horizontal,
}

/// The typographic role of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum TextStyle {
    #[default]
    Body,
    Caption,
    Title,
    Display,
    Mono,
}

/// The colour role of a text, icon or badge. The host maps it to its
/// palette, so a gadget never names a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Tone {
    #[default]
    Normal,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

/// How a time is written out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum TimeStyle {
    #[default]
    Relative,
    Date,
    DateTime,
}

/// The size of an icon node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum IconSize {
    Small,
    #[default]
    Regular,
}

/// The value of one line in a facts node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case", rename_all_fields = "kebab-case")]
#[non_exhaustive]
pub enum FactValue {
    Text(String),
    Time {
        unix_seconds: i64,
        #[serde(default)]
        style: TimeStyle,
    },
}

/// Children laid out along `axis`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct StackNode<M> {
    #[serde(default)]
    pub axis: Axis,
    #[serde(default)]
    pub gap: Gap,
    #[serde(default)]
    pub align: Align,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node<M>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct TextNode {
    #[serde(rename = "text")]
    pub content: String,
    #[serde(default)]
    pub style: TextStyle,
    #[serde(default)]
    pub tone: Tone,
    /// UTF-16 code unit offsets to highlight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<u32>,
    /// `None` lets the text wrap as far as the frame allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct IconNode {
    pub icon: Icon,
    #[serde(default)]
    pub size: IconSize,
    #[serde(default)]
    pub tone: Tone,
    /// What a screen reader says for the icon; without one the icon is
    /// decorative and skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct BadgeNode {
    pub label: String,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct FactsNode {
    #[serde(with = "crate::shapes::facts")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<crate::shapes::FactLine>"))]
    pub facts: Vec<(String, FactValue)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct ProgressNode {
    pub label: String,
    /// `None` is an indeterminate bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct TimeNode {
    pub unix_seconds: i64,
    #[serde(default)]
    pub style: TimeStyle,
}

/// A divider holds no property.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DividerNode {}

/// A spacer holds no property.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpacerNode {}

/// Where a section of a collection starts: it holds the items from
/// `first` up to the next section's first item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct SectionStart {
    pub title: String,
    /// The index of the section's first item in the whole list.
    pub first: u32,
}

/// The one list of a view the user moves through, as one tree carries it:
/// the items of a window of the whole list, or all of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct CollectionNode<M> {
    /// What a screen reader names the list by.
    #[serde(default)]
    pub label: String,
    /// The items from `offset` on, in the gadget's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item<M>>,
    /// How many items the whole list holds. A list sent whole leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    /// The index of the first of `items` in the whole list.
    #[serde(default)]
    pub offset: u32,
    /// Every section of the whole list, in the order of their first items.
    /// Items before the first section belong to no section.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionStart>,
    /// What shows when the list has no item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<EmptyNode>,
    /// The empty state's primary action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_action: Option<Action<M>>,
    /// The key selected when the view opens or the query changes. Only a
    /// list that goes whole carries it; `initial_index` answers it always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<Key>,
    /// The index of the `initial` key in the whole list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_index: Option<u32>,
    /// The index of the key the host has selected, while the query is the
    /// one it was selected under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_index: Option<u32>,
    /// The index of the key of this call's `select` effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select_index: Option<u32>,
    /// Set when the host filters the list by the query with the model
    /// crate's matcher; without it the gadget filters. On the wire it is
    /// the flag `matcher`.
    #[serde(
        default,
        with = "crate::shapes::matcher_flag",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "schema", schemars(with = "Option<bool>"))]
    pub matcher: Option<MatcherFilter>,
    /// The host shows progress and keeps the items it has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loading: bool,
    /// Rows of one height class, or a grid of cells.
    #[serde(with = "crate::shapes::layout")]
    #[cfg_attr(feature = "schema", schemars(with = "crate::shapes::LayoutShape"))]
    pub layout: CollectionLayout,
    /// The matcher filtered the list by the query where it was built, so
    /// `items` and `total` count the matches and the host does not filter
    /// again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub matcher_applied: bool,
    /// The query left no item of a list that had some.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_matches: bool,
    /// The list turned into a node outside `window::scope` while too long
    /// to go whole, so it carries the default window (the first items, no
    /// query) instead of the one the host asked for. The SDK warns about a
    /// view's tree that holds one; it never reaches the wire.
    #[serde(skip)]
    pub unscoped: bool,
}

/// A title in the place of content that is not there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct EmptyNode {
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
}

/// A view's status line, which the host announces when it changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct StatusNode {
    pub text: String,
}

/// Two panes side by side; the first takes `share` of the width.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct SplitNode<M> {
    #[serde(default)]
    pub share: Share,
    pub first: Box<Node<M>>,
    pub second: Box<Node<M>>,
}

/// The detail of the collection's item `for_key`. Without a key and
/// content it stands for the host's loading placeholder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct DetailNode<M> {
    #[serde(rename = "for", default, skip_serializing_if = "Option::is_none")]
    pub for_key: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Box<Node<M>>>,
}

/// A titled, bordered group of display nodes, drawn one below the other
/// with a hairline between neighbours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct GroupNode<M> {
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node<M>>,
}

/// An area that scrolls its one child on its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(
    rename_all = "kebab-case",
    bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>")
)]
pub struct ScrollNode<M> {
    pub child: Box<Node<M>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct CodeNode {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrap: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct MarkdownNode {
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub struct ImageNode {
    #[serde(with = "crate::shapes::image_source")]
    #[cfg_attr(feature = "schema", schemars(with = "crate::shapes::ImageSourceShape"))]
    pub source: ImageRef,
    pub alt: Alt,
    #[serde(default)]
    pub fit: ImageFit,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>"))]
#[non_exhaustive]
pub enum Kind<M> {
    #[serde(rename = "ts.stack")]
    Stack(StackNode<M>),
    #[serde(rename = "ts.group")]
    Group(GroupNode<M>),
    #[serde(rename = "ts.divider")]
    Divider(DividerNode),
    #[serde(rename = "ts.spacer")]
    Spacer(SpacerNode),
    #[serde(rename = "ts.text")]
    Text(TextNode),
    #[serde(rename = "ts.icon")]
    Icon(IconNode),
    #[serde(rename = "ts.badge")]
    Badge(BadgeNode),
    #[serde(rename = "ts.facts")]
    Facts(FactsNode),
    #[serde(rename = "ts.progress")]
    Progress(ProgressNode),
    #[serde(rename = "ts.time")]
    Time(TimeNode),
    /// An inline view standing in a view, above its collection. Boxed, as
    /// an inline holds a node itself.
    #[serde(rename = "ts.inline")]
    Inline(Box<Inline<M>>),
    #[serde(rename = "ts.collection")]
    Collection(CollectionNode<M>),
    #[serde(rename = "ts.empty")]
    Empty(EmptyNode),
    #[serde(rename = "ts.status")]
    Status(StatusNode),
    #[serde(rename = "ts.split")]
    Split(SplitNode<M>),
    #[serde(rename = "ts.detail")]
    Detail(DetailNode<M>),
    #[serde(rename = "ts.scroll")]
    Scroll(ScrollNode<M>),
    #[serde(rename = "ts.code")]
    Code(CodeNode),
    #[serde(rename = "ts.markdown")]
    Markdown(MarkdownNode),
    #[serde(rename = "ts.image")]
    Image(ImageNode),
}

/// One node of the display tree. `M` is the message type of the actions
/// a node can hold: the inline, the collection's items and its empty
/// state hold actions, the display nodes hold none. [`Content`] is
/// `Node<Never>`, so an inline refuses a node of any other message type
/// at compile time.
///
/// ```compile_fail
/// // `Content` is `Node<Never>`, and `Never` has no value, so no
/// // action can reach it. A node of another message type is a
/// // different type and `inline` rejects it.
/// use torchsnap_gadget_ui::ui;
/// use torchsnap_gadget_ui::model;
/// let node: ui::Node<u8> = ui::text("x").into();
/// let _ = ui::inline("k", "t", node);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>"))]
pub struct Node<M> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    kind: Kind<M>,
    // Without a use outside the recursion through `kind`, the compiler
    // cannot tell what `M` is for.
    #[serde(skip)]
    _message: PhantomData<fn() -> M>,
}

impl<M> Node<M> {
    pub(crate) fn new(key: Option<String>, kind: Kind<M>) -> Self {
        Self {
            key,
            kind,
            _message: PhantomData,
        }
    }

    pub fn kind(&self) -> &Kind<M> {
        &self.kind
    }

    /// The nodes the tree takes on the wire's counts: the node, each row
    /// of a collection with its accessories and cell, the collection's
    /// empty state and an inline's content. The host caps a tree by this
    /// number, and the SDK shortens a window by it.
    pub fn wire_nodes(&self) -> usize {
        match &self.kind {
            Kind::Stack(stack) => 1 + stack.children.iter().map(Node::wire_nodes).sum::<usize>(),
            Kind::Group(group) => 1 + group.children.iter().map(Node::wire_nodes).sum::<usize>(),
            Kind::Split(split) => 1 + split.first.wire_nodes() + split.second.wire_nodes(),
            Kind::Detail(detail) => {
                1 + detail
                    .content
                    .as_ref()
                    .map_or(0, |content| content.wire_nodes())
            }
            Kind::Scroll(scroll) => 1 + scroll.child.wire_nodes(),
            Kind::Inline(inline) => inline.wire_nodes(),
            Kind::Collection(collection) => {
                1 + collection.items.iter().map(Item::wire_nodes).sum::<usize>()
                    + usize::from(collection.empty.is_some())
            }
            _ => 1,
        }
    }

    /// The nodes the rows of the tree's collection take, counted as
    /// [`Node::wire_nodes`] does; 0 without a collection.
    pub fn item_wire_nodes(&self) -> usize {
        match &self.kind {
            Kind::Collection(collection) => collection.items.iter().map(Item::wire_nodes).sum(),
            Kind::Stack(stack) => stack.children.iter().map(Node::item_wire_nodes).sum(),
            Kind::Group(group) => group.children.iter().map(Node::item_wire_nodes).sum(),
            Kind::Split(split) => split.first.item_wire_nodes() + split.second.item_wire_nodes(),
            Kind::Detail(detail) => detail.content.as_ref().map_or(0, |c| c.item_wire_nodes()),
            Kind::Scroll(scroll) => scroll.child.item_wire_nodes(),
            _ => 0,
        }
    }

    /// The tree with every command turned into another by `convert`, the
    /// one place that knows where a tree holds commands: the actions of
    /// items, inlines and empty states. Everything else is copied.
    pub(crate) fn map_commands<D>(
        &self,
        convert: &mut crate::encode::Convert<'_, M, D>,
    ) -> Result<Node<D>, crate::encode::EncodeError> {
        let many = |nodes: &[Node<M>], convert: &mut crate::encode::Convert<'_, M, D>| {
            nodes
                .iter()
                .map(|node| node.map_commands(convert))
                .collect::<Result<Vec<_>, _>>()
        };
        let kind = match &self.kind {
            Kind::Stack(stack) => Kind::Stack(StackNode {
                axis: stack.axis,
                gap: stack.gap,
                align: stack.align,
                children: many(&stack.children, convert)?,
            }),
            Kind::Group(group) => Kind::Group(GroupNode {
                title: group.title.clone(),
                children: many(&group.children, convert)?,
            }),
            Kind::Split(split) => Kind::Split(SplitNode {
                share: split.share,
                first: Box::new(split.first.map_commands(convert)?),
                second: Box::new(split.second.map_commands(convert)?),
            }),
            Kind::Detail(detail) => Kind::Detail(DetailNode {
                for_key: detail.for_key.clone(),
                content: match &detail.content {
                    Some(content) => Some(Box::new(content.map_commands(convert)?)),
                    None => None,
                },
            }),
            Kind::Scroll(scroll) => Kind::Scroll(ScrollNode {
                child: Box::new(scroll.child.map_commands(convert)?),
            }),
            Kind::Inline(inline) => Kind::Inline(Box::new(inline.map_commands(convert)?)),
            Kind::Collection(collection) => Kind::Collection(CollectionNode {
                label: collection.label.clone(),
                items: collection
                    .items
                    .iter()
                    .map(|item| item.map_commands(convert))
                    .collect::<Result<Vec<_>, _>>()?,
                total: collection.total,
                offset: collection.offset,
                sections: collection.sections.clone(),
                empty: collection.empty.clone(),
                empty_action: match &collection.empty_action {
                    Some(action) => Some(crate::Action {
                        label: action.label.clone(),
                        command: convert(&action.command).map_err(|reason| {
                            crate::encode::EncodeError {
                                slot: crate::Slot::Primary,
                                reason,
                            }
                        })?,
                        destructive: action.destructive,
                    }),
                    None => None,
                },
                initial: collection.initial.clone(),
                initial_index: collection.initial_index,
                selected_index: collection.selected_index,
                select_index: collection.select_index,
                matcher: collection.matcher,
                loading: collection.loading,
                layout: collection.layout,
                matcher_applied: collection.matcher_applied,
                no_matches: collection.no_matches,
                unscoped: collection.unscoped,
            }),
            Kind::Divider(divider) => Kind::Divider(divider.clone()),
            Kind::Spacer(spacer) => Kind::Spacer(spacer.clone()),
            Kind::Text(text) => Kind::Text(text.clone()),
            Kind::Icon(icon) => Kind::Icon(icon.clone()),
            Kind::Badge(badge) => Kind::Badge(badge.clone()),
            Kind::Facts(facts) => Kind::Facts(facts.clone()),
            Kind::Progress(progress) => Kind::Progress(progress.clone()),
            Kind::Time(time) => Kind::Time(time.clone()),
            Kind::Empty(empty) => Kind::Empty(empty.clone()),
            Kind::Status(status) => Kind::Status(status.clone()),
            Kind::Code(code) => Kind::Code(code.clone()),
            Kind::Markdown(markdown) => Kind::Markdown(markdown.clone()),
            Kind::Image(image) => Kind::Image(image.clone()),
        };
        Ok(Node::new(self.key.clone(), kind))
    }

    /// The identity the gadget gave the node, if any.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
}

/// The tree an inline view draws: display nodes only, no actions.
pub type Content = Node<crate::Never>;
