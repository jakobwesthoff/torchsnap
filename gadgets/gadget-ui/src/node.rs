// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The display tree a gadget draws with. Gadgets build it with the
//! functions in [`crate::ui`]; the fields stay open for the encoder and
//! the validator, which take it apart.

use std::marker::PhantomData;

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
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Axis {
    #[default]
    Vertical,
    Horizontal,
}

/// The typographic role of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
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
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum IconSize {
    Small,
    #[default]
    Regular,
}

/// The value of one line in a facts node.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum FactValue {
    Text(String),
    Time { unix_seconds: i64, style: TimeStyle },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackNode<M> {
    pub axis: Axis,
    pub gap: Gap,
    pub align: Align,
    pub children: Vec<Node<M>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextNode {
    pub content: String,
    pub style: TextStyle,
    pub tone: Tone,
    /// UTF-16 code unit offsets to highlight.
    pub highlights: Vec<u32>,
    /// `None` lets the text wrap as far as the frame allows.
    pub max_lines: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IconNode {
    pub icon: Icon,
    pub size: IconSize,
    pub tone: Tone,
    /// What a screen reader says for the icon; without one the icon is
    /// decorative and skipped.
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BadgeNode {
    pub label: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FactsNode {
    pub facts: Vec<(String, FactValue)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProgressNode {
    pub label: String,
    /// `None` is an indeterminate bar.
    pub fraction: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimeNode {
    pub unix_seconds: i64,
    pub style: TimeStyle,
}

/// Where a section of a collection starts: it holds the items from
/// `first` up to the next section's first item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionStart {
    pub title: String,
    /// The index of the section's first item in the whole list.
    pub first: usize,
}

/// The one list of a view the user moves through, as one tree carries it:
/// the items of a window of the whole list, or all of them.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionNode<M> {
    /// What a screen reader names the list by.
    pub label: String,
    /// The items from `offset` on, in the gadget's order.
    pub items: Vec<Item<M>>,
    /// How many items the whole list holds.
    pub total: u32,
    /// The index of the first of `items` in the whole list.
    pub offset: u32,
    /// Every section of the whole list, in the order of their first items.
    /// Items before the first section belong to no section.
    pub sections: Vec<SectionStart>,
    /// What shows when the list has no item.
    pub empty: Option<EmptyNode>,
    /// The empty state's primary action.
    pub empty_action: Option<Action<M>>,
    /// The key selected when the view opens or the query changes. Only a
    /// list that goes whole carries it; `initial_index` answers it always.
    pub initial: Option<Key>,
    /// The index of the `initial` key in the whole list.
    pub initial_index: Option<u32>,
    /// The index of the key the host has selected, while the query is the
    /// one it was selected under.
    pub selected_index: Option<u32>,
    /// The index of the key of this call's `select` effect.
    pub select_index: Option<u32>,
    /// Set when the host filters the list by the query with the model
    /// crate's matcher; without it the gadget filters.
    pub matcher: Option<MatcherFilter>,
    /// The host shows progress and keeps the items it has.
    pub loading: bool,
    /// Rows of one height class, or a grid of cells.
    pub layout: CollectionLayout,
    /// The matcher filtered the list by the query where it was built, so
    /// `items` and `total` count the matches and the host does not filter
    /// again.
    pub matcher_applied: bool,
    /// The query left no item of a list that had some.
    pub no_matches: bool,
    /// The list turned into a node outside `window::scope` while too long
    /// to go whole, so it carries the default window (the first items, no
    /// query) instead of the one the host asked for. The SDK warns about a
    /// view's tree that holds one; it never reaches the wire.
    pub unscoped: bool,
}

/// A title in the place of content that is not there.
#[derive(Debug, Clone, PartialEq)]
pub struct EmptyNode {
    pub title: String,
    pub description: Option<String>,
    pub icon: Option<Icon>,
}

/// A view's status line, which the host announces when it changes.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusNode {
    pub text: String,
}

/// Two panes side by side; the first takes `share` of the width.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitNode<M> {
    pub share: Share,
    pub first: Box<Node<M>>,
    pub second: Box<Node<M>>,
}

/// The detail of the collection's item `for_key`. Without a key and
/// content it stands for the host's loading placeholder.
#[derive(Debug, Clone, PartialEq)]
pub struct DetailNode<M> {
    pub for_key: Option<Key>,
    pub content: Option<Box<Node<M>>>,
}

/// A titled, bordered group of display nodes, drawn one below the other
/// with a hairline between neighbours.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupNode<M> {
    pub title: String,
    pub children: Vec<Node<M>>,
}

/// An area that scrolls its one child on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollNode<M> {
    pub child: Box<Node<M>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodeNode {
    pub text: String,
    pub wrap: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownNode {
    pub source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageNode {
    pub source: ImageRef,
    pub alt: Alt,
    pub fit: ImageFit,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Kind<M> {
    Stack(StackNode<M>),
    Group(GroupNode<M>),
    Divider,
    Spacer,
    Text(TextNode),
    Icon(IconNode),
    Badge(BadgeNode),
    Facts(FactsNode),
    Progress(ProgressNode),
    Time(TimeNode),
    /// An inline view standing in a view, above its collection. Boxed, as
    /// an inline holds a node itself.
    Inline(Box<Inline<M>>),
    Collection(CollectionNode<M>),
    Empty(EmptyNode),
    Status(StatusNode),
    Split(SplitNode<M>),
    Detail(DetailNode<M>),
    Scroll(ScrollNode<M>),
    Code(CodeNode),
    Markdown(MarkdownNode),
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
#[derive(Debug, Clone, PartialEq)]
pub struct Node<M> {
    key: Option<String>,
    kind: Kind<M>,
    // Without a use outside the recursion through `kind`, the compiler
    // cannot tell what `M` is for.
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

    /// The identity the gadget gave the node, if any.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
}

/// The tree an inline view draws: display nodes only, no actions.
pub type Content = Node<crate::Never>;
