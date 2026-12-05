// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The builders of a view's panes and of the content that fills them: the
//! split with its detail, a scrolled area, code, markdown and images.

use std::fmt;
use std::sync::Arc;

use crate::collection::Collection;
use crate::item::Cell;
use crate::node::{
    CodeNode, DetailNode, ImageNode, Kind, MarkdownNode, Node, ScrollNode, SplitNode,
};
use crate::ui::Key;

/// How much of the width a split gives its first pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Share {
    Third,
    #[default]
    TwoFifths,
    Half,
}

impl Share {
    /// The first pane's part of the width.
    pub fn fraction(self) -> f32 {
        match self {
            Share::Third => 1.0 / 3.0,
            Share::TwoFifths => 2.0 / 5.0,
            Share::Half => 0.5,
        }
    }
}

/// Two panes side by side, see [`split`].
#[derive(Debug, Clone, PartialEq)]
pub struct Split<M> {
    key: Option<String>,
    node: SplitNode<M>,
}

/// `first` and `second` side by side, the first taking `share` of the
/// width. A view's split is the last thing of its tree, at the root or in
/// its vertical stacks: display nodes and the inline before it take their
/// natural height across the whole width, and the split takes the rest of
/// the room. The first pane holds the collection, when the view has one;
/// the second holds display content or the collection's detail.
pub fn split<M>(share: Share, first: impl Into<Node<M>>, second: impl Into<Node<M>>) -> Split<M> {
    Split {
        key: None,
        node: SplitNode {
            share,
            first: Box::new(first.into()),
            second: Box::new(second.into()),
        },
    }
}

/// `list` with the detail of its selected item beside it, in two fifths
/// and three fifths of the width. With `None` the detail pane shows the
/// host's loading placeholder, as it does while a detail's key differs
/// from the selection.
pub fn with_detail<M, L>(list: Collection<'_, M, L>, detail: Option<Detail<M>>) -> Split<M> {
    let detail = detail.unwrap_or(Detail {
        node: DetailNode {
            for_key: None,
            content: None,
        },
    });
    split(Share::TwoFifths, list, detail)
}

impl<M> Split<M> {
    common_methods!();
}

impl<M> From<Split<M>> for Node<M> {
    fn from(split: Split<M>) -> Self {
        Node::new(split.key, Kind::Split(split.node))
    }
}

/// The detail of one item, see [`detail`].
#[derive(Debug, Clone, PartialEq)]
pub struct Detail<M> {
    node: DetailNode<M>,
}

/// What the detail pane shows for the item `for_key`. The host shows it
/// only while that item is selected, and its loading placeholder while the
/// selection has moved on and the view has not answered yet.
pub fn detail<M>(for_key: impl Into<Key>, content: impl Into<Node<M>>) -> Detail<M> {
    Detail {
        node: DetailNode {
            for_key: Some(for_key.into()),
            content: Some(Box::new(content.into())),
        },
    }
}

impl<M> From<Detail<M>> for Node<M> {
    fn from(detail: Detail<M>) -> Self {
        Node::new(None, Kind::Detail(detail.node))
    }
}

/// A scrolled area, see [`scroll`].
#[derive(Debug, Clone, PartialEq)]
pub struct Scroll<M> {
    key: String,
    node: ScrollNode<M>,
}

/// `child` in an area that fills its pane and scrolls on its own. The key
/// lets the host keep the scroll position across trees.
pub fn scroll<M>(key: impl Into<String>, child: impl Into<Node<M>>) -> Scroll<M> {
    Scroll {
        key: key.into(),
        node: ScrollNode {
            child: Box::new(child.into()),
        },
    }
}

impl<M> From<Scroll<M>> for Node<M> {
    fn from(scroll: Scroll<M>) -> Self {
        Node::new(Some(scroll.key), Kind::Scroll(scroll.node))
    }
}

/// Text in a monospaced face, see [`code`].
#[derive(Debug, Clone, PartialEq)]
pub struct Code {
    key: Option<String>,
    node: CodeNode,
}

/// `text` line by line in a monospaced face, filling its pane and
/// scrolling on its own. Lines are clipped at the pane's edge unless
/// [`Code::wrap`] is set.
pub fn code(text: impl Into<String>) -> Code {
    Code {
        key: None,
        node: CodeNode {
            text: text.into(),
            wrap: false,
        },
    }
}

impl Code {
    common_methods!();

    /// Break long lines at the pane's edge instead of clipping them.
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.node.wrap = wrap;
        self
    }
}

impl<M> From<Code> for Node<M> {
    fn from(code: Code) -> Self {
        Node::new(code.key, Kind::Code(code.node))
    }
}

/// A markdown document, see [`markdown`].
#[derive(Debug, Clone, PartialEq)]
pub struct Markdown {
    key: Option<String>,
    node: MarkdownNode,
}

/// `source` as markdown. The host parses it and opens a link only when the
/// gadget may open its scheme.
pub fn markdown(source: impl Into<String>) -> Markdown {
    Markdown {
        key: None,
        node: MarkdownNode {
            source: source.into(),
        },
    }
}

impl Markdown {
    common_methods!();
}

impl<M> From<Markdown> for Node<M> {
    fn from(markdown: Markdown) -> Self {
        Node::new(markdown.key, Kind::Markdown(markdown.node))
    }
}

/// Where an image's pixels come from.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageRef {
    /// A file of the gadget's package, by its path inside the package.
    Asset(String),
    /// Bytes the view holds, under a key of its choice. The SDK sends them
    /// once per session; the tree names the key.
    Bytes { key: Key, bytes: Arc<[u8]> },
    /// Bytes sent under this key before, by a [`ImageRef::Bytes`] of the
    /// same session.
    Key(Key),
}

impl ImageRef {
    pub fn asset(path: impl Into<String>) -> Self {
        Self::Asset(path.into())
    }

    pub fn bytes(key: impl Into<Key>, bytes: impl Into<Arc<[u8]>>) -> Self {
        Self::Bytes {
            key: key.into(),
            bytes: bytes.into(),
        }
    }

    pub fn key(key: impl Into<Key>) -> Self {
        Self::Key(key.into())
    }

    /// The bytes the tree carries with it, for the SDK to send.
    pub fn bytes_ref(&self) -> Option<&Arc<[u8]>> {
        match self {
            Self::Bytes { bytes, .. } => Some(bytes),
            _ => None,
        }
    }

    /// The key the image's bytes are stored under, for a bytes or a key
    /// source.
    pub fn key_ref(&self) -> Option<&str> {
        match self {
            Self::Bytes { key, .. } | Self::Key(key) => Some(key),
            Self::Asset(_) => None,
        }
    }
}

/// The bytes are left out, since an image's are long and say nothing
/// to a reader of a test's output.
impl fmt::Debug for ImageRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(path) => f.debug_tuple("Asset").field(path).finish(),
            Self::Bytes { key, bytes } => f
                .debug_struct("Bytes")
                .field("key", key)
                .field("len", &bytes.len())
                .finish(),
            Self::Key(key) => f.debug_tuple("Key").field(key).finish(),
        }
    }
}

/// What a screen reader says for an image.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Alt {
    Text(String),
    /// The image adds nothing the text around it does not say, so a
    /// screen reader skips it.
    Decorative,
}

impl Alt {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn decorative() -> Self {
        Self::Decorative
    }
}

/// How an image fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ImageFit {
    /// Whole, inside the box.
    #[default]
    Contain,
    /// Filling the box, its middle kept and the rest cropped.
    Cover,
}

/// An image, see [`image`].
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    key: Option<String>,
    node: ImageNode,
}

/// An image from `source`, named `alt` for a screen reader.
pub fn image(source: ImageRef, alt: Alt) -> Image {
    Image {
        key: None,
        node: ImageNode {
            source,
            alt,
            fit: ImageFit::Contain,
        },
    }
}

impl Image {
    common_methods!();

    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.node.fit = fit;
        self
    }
}

impl<M> From<Image> for Node<M> {
    fn from(image: Image) -> Self {
        Node::new(image.key, Kind::Image(image.node))
    }
}

impl Cell {
    /// An image filling the cell.
    pub fn image(source: ImageRef, alt: Alt) -> Self {
        Self(image(source, alt).into())
    }
}

/// One image a tree names, and the item whose cell shows it.
#[derive(Debug, Clone, Copy)]
pub struct ImageUse<'n> {
    pub source: &'n ImageRef,
    /// The item's index in the whole list, for an image in a collection's
    /// cell; `None` for an image anywhere else.
    pub item: Option<u32>,
}

/// Every image `node` names, in tree order.
pub fn image_uses<M>(node: &Node<M>) -> Vec<ImageUse<'_>> {
    let mut uses = Vec::new();
    collect_images(node, None, &mut uses);
    uses
}

fn collect_images<'n, M>(node: &'n Node<M>, item: Option<u32>, uses: &mut Vec<ImageUse<'n>>) {
    match node.kind() {
        Kind::Image(image) => uses.push(ImageUse {
            source: &image.source,
            item,
        }),
        Kind::Stack(stack) => {
            for child in &stack.children {
                collect_images(child, item, uses);
            }
        }
        Kind::Group(group) => {
            for child in &group.children {
                collect_images(child, item, uses);
            }
        }
        Kind::Inline(inline) => collect_images(inline.content(), item, uses),
        Kind::Collection(collection) => {
            for (position, entry) in collection.items.iter().enumerate() {
                if let Some(cell) = entry.cell_ref() {
                    let index = collection.offset + position as u32;
                    collect_images(cell.content(), Some(index), uses);
                }
            }
        }
        Kind::Split(split) => {
            collect_images(&split.first, item, uses);
            collect_images(&split.second, item, uses);
        }
        Kind::Detail(detail) => {
            if let Some(content) = &detail.content {
                collect_images(content, item, uses);
            }
        }
        Kind::Scroll(scroll) => collect_images(&scroll.child, item, uses),
        _ => {}
    }
}
