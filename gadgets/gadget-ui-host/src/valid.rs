// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the validator hands out: nodes that passed every rule.

use std::hash::{DefaultHasher, Hash, Hasher};

use torchsnap_gadget_ui::Actions;
use torchsnap_gadget_ui::model::ImageFit;
use torchsnap_gadget_ui::model::{
    Align, Axis, FactValue, Gap, IconSize, TextStyle, TimeStyle, Tone,
};

/// A node that passed the validator, with its path from the root. `I`
/// is the icon type: the validator produces [`torchsnap_gadget_ui::Icon`], and
/// a [`Resolve`](crate::validate::Resolve) passed to a `validate_*_with`
/// function swaps it for the host's resolved icon.
///
/// Only this crate builds one, so a `ValidNode` outside it is always a
/// tree the validator passed. The host reads it through the accessors.
///
/// ```compile_fail,E0451
/// // The fields are private, so even with a kind taken from a valid
/// // tree no code outside the crate can put a node together.
/// use torchsnap_gadget_ui_host::{ValidateContent, model};
/// use torchsnap_gadget_ui::ui;
/// let valid = model::Content::from(ui::divider()).validate().expect("valid").value;
/// let _forged = model::ValidNode {
///     key: None,
///     path: "/".to_owned(),
///     key_path: "/".to_owned(),
///     state_taken: false,
///     kind: valid.kind().clone(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidNode<I> {
    pub(crate) key: Option<String>,
    pub(crate) path: String,
    /// Filled by the validator's last pass, see [`ValidNode::key_path`].
    pub(crate) key_path: String,
    /// An earlier stateful node of the tree holds the same key path.
    pub(crate) state_taken: bool,
    pub(crate) kind: ValidKind<I>,
}

/// What a valid node is. Outside the crate it is read with `..` in each
/// pattern and never built: every variant is `#[non_exhaustive]`.
///
/// ```compile_fail,E0639
/// // A variant marked `#[non_exhaustive]` cannot be built outside its
/// // crate, so no text skips the validator's cleaning.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::ui::{self, TextStyle, Tone};
/// let _forged: model::ValidKind<()> = model::ValidKind::Text {
///     content: "\u{202e}unclean".to_owned(),
///     style: TextStyle::Body,
///     tone: Tone::Normal,
///     highlights: Vec::new(),
///     max_lines: None,
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ValidKind<I> {
    #[non_exhaustive]
    Stack {
        axis: Axis,
        gap: Gap,
        align: Align,
        children: Vec<ValidNode<I>>,
    },
    /// A titled, bordered group; it holds at least one child.
    #[non_exhaustive]
    Group {
        title: String,
        children: Vec<ValidNode<I>>,
    },
    #[non_exhaustive]
    Divider,
    #[non_exhaustive]
    Spacer,
    #[non_exhaustive]
    Text {
        content: String,
        style: TextStyle,
        tone: Tone,
        highlights: Vec<u32>,
        max_lines: Option<u32>,
    },
    #[non_exhaustive]
    Icon {
        /// `None` once an icon failed the host's gate: the node stays
        /// and draws nothing.
        icon: Option<I>,
        size: IconSize,
        tone: Tone,
        /// What a screen reader says; `None` for a decorative icon.
        label: Option<String>,
    },
    #[non_exhaustive]
    Badge { label: String, tone: Tone },
    #[non_exhaustive]
    Facts { facts: Vec<(String, FactValue)> },
    #[non_exhaustive]
    Progress {
        label: String,
        fraction: Option<f64>,
    },
    #[non_exhaustive]
    Time { unix_seconds: i64, style: TimeStyle },
    /// A view's empty state standing on its own, without an action.
    #[non_exhaustive]
    Empty {
        title: String,
        description: Option<String>,
        icon: Option<I>,
    },
    /// A view's status line; a view has at most one.
    #[non_exhaustive]
    Status { text: String },
    /// An area that scrolls its child on its own; it has a key.
    #[non_exhaustive]
    Scroll { child: Box<ValidNode<I>> },
    /// Block text in a monospaced face, at most 128 000 chars.
    #[non_exhaustive]
    Code { text: String, wrap: bool },
    /// A markdown source, at most 128 000 chars. Core parses it once.
    #[non_exhaustive]
    Markdown { source: String },
    #[non_exhaustive]
    Image {
        /// `None` draws the host's placeholder: the tree named more
        /// images than the host takes.
        source: Option<ImageSource>,
        /// `None` for a decorative image a screen reader skips.
        alt: Option<String>,
        fit: ImageFit,
    },
}

/// Where a valid image's pixels come from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ImageSource {
    /// A file of the gadget's package, by its cleaned path.
    Asset(String),
    /// Bytes the session sent under this key.
    Key(String),
}

impl<I> ValidNode<I> {
    /// The identity the gadget gave the node, after cleaning.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// The parent's path plus this node's key, with `%`, `/` and `#`
    /// escaped, or `#` and its child position: `/card/#0`. The root's
    /// path is `/`. No two nodes of one tree share a path.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn kind(&self) -> &ValidKind<I> {
        &self.kind
    }

    /// The identity the host keeps the node's state by: the keys of its
    /// keyed ancestors and its own key, or `#n` for a node without a key,
    /// counting it among the siblings that have none. An ancestor without
    /// a key adds nothing, so a sibling that comes and goes before a keyed
    /// node does not change it, as it changes [`ValidNode::path`].
    pub fn key_path(&self) -> &str {
        &self.key_path
    }

    /// The key path for a node whose state the host keeps (a scroll's
    /// offset, a code view's scroll, the focused link of markdown), unless
    /// an earlier such node of the tree took the same key path. `None` for
    /// every other node; the host then keeps no state for it.
    pub fn state_key(&self) -> Option<&str> {
        let stateful = matches!(
            self.kind,
            ValidKind::Scroll { .. } | ValidKind::Code { .. } | ValidKind::Markdown { .. }
        );
        (stateful && !self.state_taken).then_some(self.key_path.as_str())
    }

    /// The same tree with every icon passed through `resolve`. An icon
    /// `resolve` returns `None` for is dropped; its node stays.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidNode<J> {
        let kind = match self.kind {
            ValidKind::Stack {
                axis,
                gap,
                align,
                children,
            } => ValidKind::Stack {
                axis,
                gap,
                align,
                children: children
                    .into_iter()
                    .map(|child| child.map_icons(resolve))
                    .collect(),
            },
            ValidKind::Group { title, children } => ValidKind::Group {
                title,
                children: children
                    .into_iter()
                    .map(|child| child.map_icons(resolve))
                    .collect(),
            },
            ValidKind::Divider => ValidKind::Divider,
            ValidKind::Spacer => ValidKind::Spacer,
            ValidKind::Text {
                content,
                style,
                tone,
                highlights,
                max_lines,
            } => ValidKind::Text {
                content,
                style,
                tone,
                highlights,
                max_lines,
            },
            ValidKind::Icon {
                icon,
                size,
                tone,
                label,
            } => ValidKind::Icon {
                icon: icon.and_then(&mut *resolve),
                size,
                tone,
                label,
            },
            ValidKind::Badge { label, tone } => ValidKind::Badge { label, tone },
            ValidKind::Facts { facts } => ValidKind::Facts { facts },
            ValidKind::Progress { label, fraction } => ValidKind::Progress { label, fraction },
            ValidKind::Time {
                unix_seconds,
                style,
            } => ValidKind::Time {
                unix_seconds,
                style,
            },
            ValidKind::Empty {
                title,
                description,
                icon,
            } => ValidKind::Empty {
                title,
                description,
                icon: icon.and_then(&mut *resolve),
            },
            ValidKind::Status { text } => ValidKind::Status { text },
            ValidKind::Scroll { child } => ValidKind::Scroll {
                child: Box::new(child.map_icons(resolve)),
            },
            ValidKind::Code { text, wrap } => ValidKind::Code { text, wrap },
            ValidKind::Markdown { source } => ValidKind::Markdown { source },
            ValidKind::Image { source, alt, fit } => ValidKind::Image { source, alt, fit },
        };
        ValidNode {
            key: self.key,
            path: self.path,
            key_path: self.key_path,
            state_taken: self.state_taken,
            kind,
        }
    }

    /// The same tree with the highlight offsets of every text passed
    /// through `convert`, which gets the text and its offsets. The
    /// validator's offsets count UTF-16 units; a host that marks text by
    /// another unit converts them here.
    pub(crate) fn map_highlights(
        mut self,
        convert: &mut impl FnMut(&str, Vec<u32>) -> Vec<u32>,
    ) -> Self {
        self.convert_highlights(convert);
        self
    }

    fn convert_highlights(&mut self, convert: &mut impl FnMut(&str, Vec<u32>) -> Vec<u32>) {
        match &mut self.kind {
            ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
                for child in children {
                    child.convert_highlights(convert);
                }
            }
            ValidKind::Text {
                content,
                highlights,
                ..
            } => *highlights = convert(content, std::mem::take(highlights)),
            ValidKind::Scroll { child } => child.convert_highlights(convert),
            // No other kind carries text offsets.
            _ => {}
        }
    }

    /// Feed what the user reads of this tree into `hasher`: every text,
    /// label and value, without highlights or layout.
    fn hash_text(&self, hasher: &mut DefaultHasher) {
        match &self.kind {
            ValidKind::Stack { children, .. } => {
                for child in children {
                    child.hash_text(hasher);
                }
            }
            ValidKind::Group { title, children } => {
                title.hash(hasher);
                for child in children {
                    child.hash_text(hasher);
                }
            }
            ValidKind::Text { content, .. } => content.hash(hasher),
            ValidKind::Badge { label, .. } | ValidKind::Progress { label, .. } => {
                label.hash(hasher);
            }
            ValidKind::Facts { facts } => {
                for (label, value) in facts {
                    label.hash(hasher);
                    match value {
                        FactValue::Text(text) => text.hash(hasher),
                        FactValue::Time { unix_seconds, .. } => unix_seconds.hash(hasher),
                        // `FactValue` is `non_exhaustive` for authors; a
                        // value added later hashes through its debug form.
                        other => format!("{other:?}").hash(hasher),
                    }
                }
            }
            ValidKind::Time { unix_seconds, .. } => unix_seconds.hash(hasher),
            ValidKind::Empty {
                title, description, ..
            } => {
                title.hash(hasher);
                description.hash(hasher);
            }
            ValidKind::Status { text } => text.hash(hasher),
            ValidKind::Scroll { child } => child.hash_text(hasher),
            ValidKind::Code { text, .. } => text.hash(hasher),
            ValidKind::Markdown { source } => source.hash(hasher),
            ValidKind::Image { alt, .. } => alt.hash(hasher),
            ValidKind::Icon { label, .. } => label.hash(hasher),
            ValidKind::Divider | ValidKind::Spacer => {}
        }
    }
}

/// Feed every filled slot's label, command and destructive flag into
/// `hasher`, in slot order.
fn hash_actions(actions: &Actions<String>, hasher: &mut DefaultHasher) {
    for (slot, action) in actions.iter() {
        slot.wire_name().hash(hasher);
        action.label.hash(hasher);
        action.command.hash(hasher);
        action.destructive.hash(hasher);
    }
}

/// An inline view that passed the validator.
///
/// Only this crate builds or changes one, like a [`ValidNode`]. The host
/// reads it through the accessors and takes it apart with
/// [`ValidInline::into_parts`].
///
/// ```compile_fail,E0616
/// // The fields are private, so no code outside the crate can give a
/// // valid view the blank title the validator refuses.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::ui;
/// use torchsnap_gadget_ui_host::model::Caps;
/// let wire = ui::inline("result", "4", ui::text("4"))
///     .scored(900)
///     .encode_with(|_: &u8| unreachable!("no actions"))
///     .expect("encodes");
/// let mut valid = model::validate_inline(&wire, &Caps::HOST).expect("valid").value;
/// valid.title = String::new();
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidInline<I> {
    pub(crate) key: String,
    pub(crate) path: String,
    pub(crate) title: String,
    /// 0 to 1 000.
    pub(crate) score: u32,
    /// The commands are the strings the gadget encoded its messages to.
    pub(crate) actions: Actions<String>,
    pub(crate) content: ValidNode<I>,
}

/// The parts of a [`ValidInline`], as [`ValidInline::into_parts`] returns
/// them. Nothing takes them back, so building one forges nothing. The
/// content stays a [`ValidNode`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ValidInlineParts<I> {
    pub key: String,
    pub path: String,
    pub title: String,
    /// 0 to 1 000.
    pub score: u32,
    /// The commands are the strings the gadget encoded its messages to.
    pub actions: Actions<String>,
    pub content: ValidNode<I>,
}

impl<I> ValidInline<I> {
    /// The key the gadget gave the view, after cleaning.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Where the inline stands in its tree, built like a node's path.
    /// The inline of a search response is the root, `/`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Cleaned, never blank.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// A digest of what the user reads and runs here: the title, the
    /// content's text and the actions. Two trees whose inline has the same
    /// fingerprint show the user the same stop.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.title.hash(&mut hasher);
        self.content.hash_text(&mut hasher);
        hash_actions(&self.actions, &mut hasher);
        hasher.finish()
    }

    /// 0 to 1 000.
    pub fn score(&self) -> u32 {
        self.score
    }

    /// The commands are the strings the gadget encoded its messages to.
    pub fn actions(&self) -> &Actions<String> {
        &self.actions
    }

    pub fn content(&self) -> &ValidNode<I> {
        &self.content
    }

    /// The view's parts, for a host that moves them into its own types.
    pub fn into_parts(self) -> ValidInlineParts<I> {
        ValidInlineParts {
            key: self.key,
            path: self.path,
            title: self.title,
            score: self.score,
            actions: self.actions,
            content: self.content,
        }
    }

    /// The same inline with every icon of its content passed through
    /// `resolve`.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidInline<J> {
        ValidInline {
            key: self.key,
            path: self.path,
            title: self.title,
            score: self.score,
            actions: self.actions,
            content: self.content.map_icons(resolve),
        }
    }

    /// The same inline with the highlights of its content passed through
    /// `convert`, as [`ValidNode::map_highlights`] does.
    pub(crate) fn map_highlights(
        mut self,
        convert: &mut impl FnMut(&str, Vec<u32>) -> Vec<u32>,
    ) -> Self {
        self.content = self.content.map_highlights(convert);
        self
    }
}

/// What a row of a view's list shows at its right edge.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ValidAccessory<I> {
    Text(String),
    Time {
        unix_seconds: i64,
    },
    Badge {
        label: String,
        tone: Tone,
    },
    #[non_exhaustive]
    Icon {
        /// `None` once the icon failed the host's gate: the slot stays
        /// empty.
        icon: Option<I>,
        /// What a screen reader says; `None` for a decorative icon.
        label: Option<String>,
    },
}

impl<I> ValidAccessory<I> {
    fn map_icon<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidAccessory<J> {
        match self {
            ValidAccessory::Text(text) => ValidAccessory::Text(text),
            ValidAccessory::Time { unix_seconds } => ValidAccessory::Time { unix_seconds },
            ValidAccessory::Badge { label, tone } => ValidAccessory::Badge { label, tone },
            ValidAccessory::Icon { icon, label } => ValidAccessory::Icon {
                icon: icon.and_then(resolve),
                label,
            },
        }
    }
}

/// One row of a results tree that passed the validator.
///
/// Only this crate builds or changes one. The host reads it through the
/// accessors and takes it apart with [`ValidItem::into_parts`].
///
/// ```compile_fail
/// // The fields are private, so no code outside the crate can put
/// // together a row whose title the validator never cleaned.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::{Actions, Icon, ui};
/// let _forged: model::ValidItem<Icon> = model::ValidItem {
///     key: "row".to_owned(),
///     title: "\u{202e}unclean".to_owned(),
///     subtitle: None,
///     score: 1_000,
///     title_highlights: Vec::new(),
///     subtitle_highlights: Vec::new(),
///     keywords: Vec::new(),
///     icon: None,
///     actions: Actions::new(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidItem<I> {
    pub(crate) key: String,
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) subtitle: Option<String>,
    pub(crate) score: u32,
    pub(crate) title_highlights: Vec<u32>,
    pub(crate) subtitle_highlights: Vec<u32>,
    pub(crate) keywords: Vec<String>,
    pub(crate) icon: Option<I>,
    pub(crate) accessories: Vec<ValidAccessory<I>>,
    pub(crate) cell: Option<ValidNode<I>>,
    pub(crate) actions: Actions<String>,
}

/// The parts of a [`ValidItem`], as [`ValidItem::into_parts`] returns
/// them. Nothing takes them back, so building one forges nothing.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ValidItemParts<I> {
    pub key: String,
    pub path: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub score: u32,
    pub title_highlights: Vec<u32>,
    pub subtitle_highlights: Vec<u32>,
    pub keywords: Vec<String>,
    pub icon: Option<I>,
    pub accessories: Vec<ValidAccessory<I>>,
    pub cell: Option<ValidNode<I>>,
    pub actions: Actions<String>,
}

impl<I> ValidItem<I> {
    /// The key the gadget gave the row, after cleaning. No two rows of
    /// one results tree share it.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Where the row stands: `/` and its key in a results tree, the
    /// collection's path and its key in a view, escaped like a node's path.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Cleaned. Never blank in a results tree; empty for an item of a
    /// view's list whose gadget sent no usable title, where the host draws
    /// its placeholder title instead.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn subtitle(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }

    pub fn score(&self) -> u32 {
        self.score
    }

    /// Offsets into the title in UTF-16 units.
    pub fn title_highlights(&self) -> &[u32] {
        &self.title_highlights
    }

    /// Offsets into the subtitle in UTF-16 units.
    pub fn subtitle_highlights(&self) -> &[u32] {
        &self.subtitle_highlights
    }

    pub fn keywords(&self) -> &[String] {
        &self.keywords
    }

    pub fn icon(&self) -> Option<&I> {
        self.icon.as_ref()
    }

    /// At most three, in a view's list only.
    pub fn accessories(&self) -> &[ValidAccessory<I>] {
        &self.accessories
    }

    /// What the item's cell shows, in a grid only: leaves in stacks.
    pub fn cell(&self) -> Option<&ValidNode<I>> {
        self.cell.as_ref()
    }

    /// The commands are the strings the gadget encoded its messages to.
    pub fn actions(&self) -> &Actions<String> {
        &self.actions
    }

    /// A digest of what the user reads and runs on this row: the title,
    /// the subtitle, the accessories' text and the actions. Highlights,
    /// keywords and the icon do not count.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.title.hash(&mut hasher);
        self.subtitle.hash(&mut hasher);
        for accessory in &self.accessories {
            match accessory {
                ValidAccessory::Text(text) => text.hash(&mut hasher),
                ValidAccessory::Time { unix_seconds } => unix_seconds.hash(&mut hasher),
                ValidAccessory::Badge { label, .. } => label.hash(&mut hasher),
                ValidAccessory::Icon { label, .. } => label.hash(&mut hasher),
            }
        }
        if let Some(cell) = &self.cell {
            cell.hash_text(&mut hasher);
        }
        hash_actions(&self.actions, &mut hasher);
        hasher.finish()
    }

    /// The same row with its icons passed through `resolve`. An icon
    /// `resolve` refuses is dropped; the row stays.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidItem<J> {
        ValidItem {
            key: self.key,
            path: self.path,
            title: self.title,
            subtitle: self.subtitle,
            score: self.score,
            title_highlights: self.title_highlights,
            subtitle_highlights: self.subtitle_highlights,
            keywords: self.keywords,
            icon: self.icon.and_then(&mut *resolve),
            accessories: self
                .accessories
                .into_iter()
                .map(|accessory| accessory.map_icon(&mut *resolve))
                .collect(),
            cell: self.cell.map(|cell| cell.map_icons(&mut *resolve)),
            actions: self.actions,
        }
    }

    /// The same row with its title and subtitle highlights passed through
    /// `convert`, as [`ValidNode::map_highlights`] does.
    pub(crate) fn map_highlights(
        mut self,
        convert: &mut impl FnMut(&str, Vec<u32>) -> Vec<u32>,
    ) -> Self {
        self.title_highlights = convert(&self.title, std::mem::take(&mut self.title_highlights));
        if let Some(subtitle) = &self.subtitle {
            self.subtitle_highlights =
                convert(subtitle, std::mem::take(&mut self.subtitle_highlights));
        }
        if let Some(cell) = &mut self.cell {
            cell.convert_highlights(convert);
        }
        self
    }

    /// The row's parts, for a host that moves them into its own types.
    pub fn into_parts(self) -> ValidItemParts<I> {
        ValidItemParts {
            key: self.key,
            path: self.path,
            title: self.title,
            subtitle: self.subtitle,
            score: self.score,
            title_highlights: self.title_highlights,
            subtitle_highlights: self.subtitle_highlights,
            keywords: self.keywords,
            icon: self.icon,
            accessories: self.accessories,
            cell: self.cell,
            actions: self.actions,
        }
    }
}

/// A results tree that passed the validator.
///
/// Only this crate builds one, so its rows are the ones the validator
/// kept, within the caps and with no key twice.
///
/// ```compile_fail,E0451
/// // The field is private, so no code outside the crate can join the
/// // rows of two valid results into one that holds the key `a` twice.
/// use torchsnap_gadget_ui_host::model;
/// use torchsnap_gadget_ui::ui;
/// use torchsnap_gadget_ui_host::model::Caps;
/// let rows = [ui::item("a", "A").scored(1)];
/// let encoded = model::encode_results(&rows, |_: &u8| unreachable!("no actions"));
/// let valid = || model::validate_results(&encoded.tree, &Caps::HOST).expect("valid").value;
/// let _forged = model::ValidResults {
///     items: valid().into_items().into_iter().chain(valid().into_items()).collect(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ValidResults<I> {
    pub(crate) items: Vec<ValidItem<I>>,
    /// How many rows past the row limit the validator cut.
    pub(crate) cut: usize,
}

impl<I> ValidResults<I> {
    /// The rows in the gadget's order.
    pub fn items(&self) -> &[ValidItem<I>] {
        &self.items
    }

    /// How many rows past the row limit the validator cut.
    pub fn cut(&self) -> usize {
        self.cut
    }

    /// The rows in the gadget's order, for a host that moves them into
    /// its own types.
    pub fn into_items(self) -> Vec<ValidItem<I>> {
        self.items
    }

    /// The same rows with every icon passed through `resolve`. A row
    /// whose icon `resolve` refuses stays and has no icon.
    pub(crate) fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidResults<J> {
        ValidResults {
            items: self
                .items
                .into_iter()
                .map(|item| item.map_icons(resolve))
                .collect(),
            cut: self.cut,
        }
    }
}
