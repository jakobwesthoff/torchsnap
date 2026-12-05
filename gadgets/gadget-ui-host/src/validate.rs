// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks the typed tree of a gadget against the host's rules.
//!
//! The decoder (`decode`) has refused what the types cannot hold. Here the
//! passes run cheapest first and any refusal ends the call: counts and
//! sizes before any text is cleaned, then one walk from the root that
//! cleans each node's text and repairs what user data can break.
//! Structural rules refuse the tree; data rules repair it.

use std::collections::{HashMap, HashSet};

use crate::decode::decode;
use crate::report::{Caps, Checked, DiagnosticKind, Diagnostics, Refusal, RefusalKind};
use crate::valid::{
    ImageSource, ValidAccessory, ValidInline, ValidItem, ValidKind, ValidNode, ValidResults,
};
use crate::valid_view::{
    Above, Filter, SectionRun, ValidCollection, ValidDetail, ValidEmpty, ValidPane, ValidSlot,
    ValidSplit, ValidView,
};
use torchsnap_gadget_ui::Never;
use torchsnap_gadget_ui::geometry::CollectionLayout;
use torchsnap_gadget_ui::layout;
use torchsnap_gadget_ui::model::{
    Accessory, Alt, CollectionNode, DetailNode, EmptyNode, FactValue, ImageNode, ImageRef, Inline,
    Item, Kind, Node, Results, ScoredInline, TextStyle, Tone,
};
use torchsnap_gadget_ui::model::{clean_block_text, clean_text, cut_graphemes, is_blank};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::{Action, Actions, Icon, Slot};

/// The latest second a `time` may name: 9999-12-31 23:59:59 UTC.
const MAX_UNIX_SECONDS: i64 = 253_402_300_799;

fn refuse(kind: RefusalKind, detail: impl Into<String>) -> Refusal {
    Refusal {
        kind,
        detail: detail.into(),
    }
}

// =========================================================
// Pass 1: counts and sizes
// =========================================================

/// The longest path a refusal text names; a longer one is cut.
const NAMED_PATH_BYTES: usize = 256;

/// A command as pass 1 sees it: the text it carries. The tree of a
/// gadget's view holds strings; the content below an inline or in a cell
/// holds none, so pass 1 reads it where it stands instead of copying it
/// into a tree of strings.
trait Command {
    fn text(&self) -> &str;
}

impl Command for String {
    fn text(&self) -> &str {
        self
    }
}

impl Command for Never {
    fn text(&self) -> &str {
        match *self {}
    }
}

/// Sizes that can be read without cleaning anything: node count, string
/// bytes, list lengths. The decoder has bounded what the text may hold,
/// so this pass runs over memory that is already of a known size.
struct Tally<'a> {
    caps: &'a Caps,
    text_bytes: usize,
    list_elements: usize,
}

impl<'a> Tally<'a> {
    fn new(caps: &'a Caps) -> Self {
        Self {
            caps,
            text_bytes: 0,
            list_elements: 0,
        }
    }

    fn text(&mut self, text: &str) {
        self.text_bytes += text.len();
    }

    fn key(&mut self, key: &str, at: &str) -> Result<(), Refusal> {
        if key.len() > self.caps.raw_key_bytes {
            return Err(refuse(
                RefusalKind::KeyTooLong,
                format!(
                    "{at}: a key of {} bytes, the limit before cleaning is {}",
                    key.len(),
                    self.caps.raw_key_bytes
                ),
            ));
        }
        self.text(key);
        Ok(())
    }

    /// A list of elements of one property: over the cap of one list it
    /// refuses the tree, and every list counts toward the whole tree's.
    /// A collection's section table counts only toward the whole tree's,
    /// since sections over the cap join the last one kept.
    fn list(&mut self, length: usize, at: &str, whole_tree_only: bool) -> Result<(), Refusal> {
        if length > self.caps.list_elements && !whole_tree_only {
            return Err(refuse(
                RefusalKind::ListTooLong,
                format!(
                    "{at}: a list has {length} elements, the limit is {}",
                    self.caps.list_elements
                ),
            ));
        }
        self.list_elements += length;
        Ok(())
    }

    fn finish_node(&self) -> Result<(), Refusal> {
        if self.list_elements > self.caps.tree_list_elements {
            return Err(refuse(
                RefusalKind::TooManyListElements,
                format!(
                    "the lists of the tree hold more than {} elements together",
                    self.caps.tree_list_elements
                ),
            ));
        }
        if self.text_bytes > self.caps.tree_text_bytes {
            return Err(refuse(
                RefusalKind::TooMuchText,
                format!(
                    "the tree holds more than {} bytes of text",
                    self.caps.tree_text_bytes
                ),
            ));
        }
        Ok(())
    }

    fn actions<C: Command>(&mut self, actions: &Actions<C>) {
        for (_, action) in actions.iter() {
            self.text(action.command.text());
            if let Some(label) = &action.label {
                self.text(label);
            }
        }
    }

    fn icon(&mut self, icon: &Icon) {
        self.text(icon_value(icon));
    }

    fn node<C: Command>(&mut self, node: &Node<C>) -> Result<(), Refusal> {
        let at = kind_name(node.kind());
        if let Some(key) = node.key() {
            self.key(key, at)?;
        }
        match node.kind() {
            Kind::Stack(stack) => {
                for child in &stack.children {
                    self.node(child)?;
                }
            }
            Kind::Group(group) => {
                self.text(&group.title);
                for child in &group.children {
                    self.node(child)?;
                }
            }
            Kind::Divider(_) | Kind::Spacer(_) | Kind::Time(_) => {}
            Kind::Text(text) => {
                self.text(&text.content);
                self.list(text.highlights.len(), at, false)?;
            }
            Kind::Icon(icon) => {
                self.icon(&icon.icon);
                self.text(icon.label.as_deref().unwrap_or_default());
            }
            Kind::Badge(badge) => self.text(&badge.label),
            Kind::Facts(facts) => {
                self.list(facts.facts.len(), at, false)?;
                for (label, value) in &facts.facts {
                    self.text(label);
                    if let FactValue::Text(text) = value {
                        self.text(text);
                    }
                }
            }
            Kind::Progress(progress) => self.text(&progress.label),
            Kind::Inline(inline) => self.inline(inline)?,
            Kind::Collection(collection) => {
                self.text(&collection.label);
                self.text(collection.initial.as_deref().unwrap_or_default());
                self.list(collection.sections.len(), at, true)?;
                for section in &collection.sections {
                    self.text(&section.title);
                }
                if let Some(empty) = &collection.empty {
                    self.empty(empty);
                }
                if let Some(action) = &collection.empty_action {
                    self.text(action.command.text());
                    self.text(action.label.as_deref().unwrap_or_default());
                }
                for item in &collection.items {
                    self.item(item)?;
                }
            }
            Kind::Empty(empty) => self.empty(empty),
            Kind::Status(status) => self.text(&status.text),
            Kind::Split(split) => {
                self.node(&split.first)?;
                self.node(&split.second)?;
            }
            Kind::Detail(detail) => {
                self.text(detail.for_key.as_deref().unwrap_or_default());
                if let Some(content) = &detail.content {
                    self.node(content)?;
                }
            }
            Kind::Scroll(scroll) => self.node(&scroll.child)?,
            Kind::Code(code) => self.text(&code.text),
            Kind::Markdown(markdown) => self.text(&markdown.source),
            Kind::Image(image) => {
                // A decoded tree names the bytes of an image by their key, so
                // no `ImageRef::Bytes` reaches the count.
                if let ImageRef::Asset(source) | ImageRef::Key(source) = &image.source {
                    self.text(source);
                }
                if let Alt::Text(alt) = &image.alt {
                    self.text(alt);
                }
            }
            _ => {}
        }
        self.finish_node()
    }

    fn empty(&mut self, empty: &EmptyNode) {
        self.text(&empty.title);
        self.text(empty.description.as_deref().unwrap_or_default());
        if let Some(icon) = &empty.icon {
            self.icon(icon);
        }
    }

    fn inline<C: Command>(&mut self, inline: &Inline<C>) -> Result<(), Refusal> {
        self.key(inline.key(), "an inline")?;
        self.text(inline.title_text());
        self.actions(inline.actions());
        self.node(inline.content())
    }

    fn item<C: Command>(&mut self, item: &Item<C>) -> Result<(), Refusal> {
        self.key(item.key(), "a row")?;
        self.text(item.title_text());
        self.text(item.subtitle_text().unwrap_or_default());
        self.list(item.keyword_list().len(), "a row's keywords", false)?;
        for keyword in item.keyword_list() {
            self.text(keyword);
        }
        self.list(
            item.title_highlight_offsets().len(),
            "a row's highlights",
            false,
        )?;
        self.list(
            item.subtitle_highlight_offsets().len(),
            "a row's highlights",
            false,
        )?;
        if let Some(icon) = item.icon_ref() {
            self.icon(icon);
        }
        self.list(item.accessory_list().len(), "a row's accessories", false)?;
        for accessory in item.accessory_list() {
            match accessory {
                Accessory::Text(text) => self.text(text),
                Accessory::Badge { label, .. } => self.text(label),
                Accessory::Icon { icon, label, .. } => {
                    self.icon(icon);
                    self.text(label.as_deref().unwrap_or_default());
                }
                _ => {}
            }
        }
        if let Some(cell) = item.cell_ref() {
            self.node(cell.content())?;
        }
        self.actions(item.actions());
        self.finish_node()
    }
}

/// The node limit for a tree that is no node: an inline's, or rows.
fn check_nodes_of(nodes: usize, caps: &Caps) -> Result<(), Refusal> {
    if nodes > caps.nodes {
        return Err(refuse(
            RefusalKind::TooManyNodes,
            format!("the tree holds {nodes} nodes, the limit is {}", caps.nodes),
        ));
    }
    Ok(())
}

fn check_nodes(root: &Node<String>, caps: &Caps) -> Result<(), Refusal> {
    let nodes = root.wire_nodes();
    if nodes > caps.nodes {
        let counts = format!("{nodes} nodes, the limit is {}", caps.nodes);
        let detail = match Crossing::new(caps).find(root) {
            Some(path) => format!(
                "{path}: node number {} of the tree brings it past its limit, {counts}",
                caps.nodes + 1
            ),
            None => counts,
        };
        return Err(refuse(RefusalKind::TooManyNodes, detail));
    }
    Ok(())
}

/// One step of the way from the root to a node.
#[derive(Clone, Copy)]
enum Step<'a> {
    /// A node, an inline, a row: its raw key and its position below the
    /// step before.
    Node {
        key: Option<&'a str>,
        position: usize,
    },
    /// The accessory of a row at this index.
    Accessory(usize),
    /// A collection's empty state.
    Empty,
}

/// Finds the node that takes a tree past the node limit, in the unit
/// `wire_nodes` counts and in tree order, and names it by its path. The
/// walk keeps `kept_children` children of a container and gives the rest
/// no path, so a node among those is not named. The search keeps the steps
/// to a node and no text: only the path of the node it finds is built, and
/// no key is cleaned or spelled before then.
struct Crossing<'a> {
    caps: &'a Caps,
    seen: usize,
    trail: Vec<Step<'a>>,
}

impl<'a> Crossing<'a> {
    fn new(caps: &'a Caps) -> Self {
        Self {
            caps,
            seen: 0,
            trail: Vec::new(),
        }
    }

    /// The path of the node past the limit, or `None` when there is none to
    /// name: a node among the cut children, a path deeper than the walk
    /// goes, or a key the count pass refuses before it is cleaned.
    fn find<C>(mut self, root: &'a Node<C>) -> Option<String> {
        if !self.node(root, 0) || self.trail.len() > self.caps.depth {
            return None;
        }
        let mut path: Option<String> = None;
        for step in &self.trail {
            path = Some(match *step {
                Step::Node { key, position } => {
                    if key.is_some_and(|key| key.len() > self.caps.raw_key_bytes) {
                        return None;
                    }
                    node_path(path.as_deref(), key.map(clean_text).as_deref(), position)
                }
                Step::Accessory(index) => format!("{}/#accessory{index}", path.as_deref()?),
                Step::Empty => format!("{}/#empty", path.as_deref()?),
            });
        }
        path.map(|path| cut_path(&path))
    }

    /// Counts one more node and says whether it is past the limit.
    fn count(&mut self) -> bool {
        self.seen += 1;
        self.seen > self.caps.nodes
    }

    /// Counts the step's node, and leaves the way to it in `trail` when it
    /// is the first past the limit.
    fn step(&mut self, step: Step<'a>) -> bool {
        self.trail.push(step);
        self.count()
    }

    fn node<C>(&mut self, node: &'a Node<C>, position: usize) -> bool {
        // An inline is counted under its own key, at the position its
        // parent put it; every other node under the key it carries.
        let key = match node.kind() {
            Kind::Inline(inline) => Some(inline.key()),
            _ => node.key(),
        };
        if self.step(Step::Node { key, position }) {
            return true;
        }
        let found = match node.kind() {
            Kind::Stack(stack) => self.children(&stack.children),
            Kind::Group(group) => self.children(&group.children),
            Kind::Split(split) => self.node(&split.first, 0) || self.node(&split.second, 1),
            Kind::Detail(detail) => detail
                .content
                .as_ref()
                .is_some_and(|content| self.node(content, 0)),
            Kind::Scroll(scroll) => self.node(&scroll.child, 0),
            Kind::Inline(inline) => self.node(inline.content(), 0),
            Kind::Collection(collection) => self.collection(collection),
            _ => false,
        };
        if !found {
            self.trail.pop();
        }
        found
    }

    fn children<C>(&mut self, children: &'a [Node<C>]) -> bool {
        children
            .iter()
            .enumerate()
            .take(self.caps.container_children)
            .any(|(position, child)| self.node(child, position))
    }

    fn collection<C>(&mut self, collection: &'a CollectionNode<C>) -> bool {
        for (position, item) in collection.items.iter().enumerate() {
            let at = Step::Node {
                key: Some(item.key()),
                position,
            };
            if self.step(at) {
                return true;
            }
            for index in 0..item.accessory_list().len() {
                if self.step(Step::Accessory(index)) {
                    return true;
                }
                self.trail.pop();
            }
            if let Some(cell) = item.cell_ref()
                && self.node(cell.content(), 0)
            {
                return true;
            }
            self.trail.pop();
        }
        if collection.empty.is_some() {
            if self.step(Step::Empty) {
                return true;
            }
            self.trail.pop();
        }
        false
    }
}

/// `path` cut at its end, which names the node, when it is longer than a
/// refusal names.
fn cut_path(path: &str) -> String {
    if path.len() <= NAMED_PATH_BYTES {
        return path.to_owned();
    }
    let mut start = path.len() - NAMED_PATH_BYTES;
    while !path.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &path[start..])
}

/// The name of a kind in the vocabulary, as a refusal and the placement
/// rules name it.
fn kind_name<C>(kind: &Kind<C>) -> &'static str {
    match kind {
        Kind::Stack(_) => "ts.stack",
        Kind::Group(_) => "ts.group",
        Kind::Divider(_) => "ts.divider",
        Kind::Spacer(_) => "ts.spacer",
        Kind::Text(_) => "ts.text",
        Kind::Icon(_) => "ts.icon",
        Kind::Badge(_) => "ts.badge",
        Kind::Facts(_) => "ts.facts",
        Kind::Progress(_) => "ts.progress",
        Kind::Time(_) => "ts.time",
        Kind::Inline(_) => "ts.inline",
        Kind::Collection(_) => "ts.collection",
        Kind::Empty(_) => "ts.empty",
        Kind::Status(_) => "ts.status",
        Kind::Split(_) => "ts.split",
        Kind::Detail(_) => "ts.detail",
        Kind::Scroll(_) => "ts.scroll",
        Kind::Code(_) => "ts.code",
        Kind::Markdown(_) => "ts.markdown",
        Kind::Image(_) => "ts.image",
        _ => "an unknown kind",
    }
}

/// The text an icon names: a hero icon's name, a data URL, a path, an
/// emoji or an app identifier.
fn icon_value(icon: &Icon) -> &str {
    match icon {
        Icon::HeroIcon(value)
        | Icon::DataUrl(value)
        | Icon::AssetIcon(value)
        | Icon::Emoji(value)
        | Icon::AppIcon(value) => value,
        _ => "",
    }
}

// =========================================================
// Pass 2: the walk
// =========================================================

/// `at` is the path of the place whose content nests too deep: the parent
/// of the node past the cap.
pub(crate) fn too_deep(at: &str, depth: usize, caps: &Caps) -> Refusal {
    refuse(
        RefusalKind::TooDeep,
        format!(
            "{at}: the content nests to depth {depth}, the limit is {}",
            caps.depth
        ),
    )
}

/// What the tree under the walk is for. An inline's content may hold
/// display nodes only, and no actions. A view's display nodes may also be
/// an empty state or the status line; the inline and the collection are
/// placed by the view's own pass, so the walk meets them only where they
/// are misplaced.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Content,
    InlineContent,
    ViewContent,
    /// The cell of a grid's item.
    CellContent,
}

/// What a grid's cell may hold.
pub(crate) const CELL_KINDS: &[&str] = &[
    "ts.stack", "ts.text", "ts.icon", "ts.badge", "ts.time", "ts.image",
];

/// Kinds an inline view cannot hold yet, though a view can. An inline
/// that uses one is refused with a reason that names a later step.
pub(crate) const LATER_KINDS: &[&str] = &["ts.scroll", "ts.group"];

/// Kinds that cannot sit in an inline view.
pub(crate) const NOT_INLINE_KINDS: &[&str] = &[
    "ts.collection",
    "ts.empty",
    "ts.status",
    "ts.detail",
    "ts.split",
    "ts.inline",
];

/// The most image sources one tree names. Each one past it keeps its
/// place and shows the host's placeholder.
const MAX_IMAGES: usize = 256;

struct Walker<'a> {
    caps: &'a Caps,
    mode: Mode,
    diagnostics: Diagnostics,
    /// A refusal found below a container: `children` cannot return it, so the walk parks it here and `validate_content` reports it.
    refused: Option<Refusal>,
    /// The text of the view's status line, once the walk met it.
    status: Option<String>,
    /// How many image sources the walk met.
    images: usize,
}

pub(crate) fn cut_block(text: &str, limit: usize) -> Option<String> {
    let total = text.chars().count();
    if total <= limit {
        return None;
    }
    let mut cut: String = text.chars().take(limit).collect();
    cut.push_str(&format!("… {} more characters", total - limit));
    Some(cut)
}

impl Walker<'_> {
    /// Keep the first refusal found below a container, where the walk
    /// cannot return it directly.
    fn park(&mut self, refusal: Refusal) {
        self.refused.get_or_insert(refusal);
    }

    /// Clean one-line text and cut it at the line limit.
    fn line(&mut self, raw: &str, path: &str) -> String {
        let cleaned = clean_text(raw);
        match cut_graphemes(&cleaned, self.caps.line_graphemes) {
            Some(cut) => {
                self.diagnostics.push(
                    DiagnosticKind::TextCut,
                    path,
                    format!("a line is cut at {} graphemes", self.caps.line_graphemes),
                );
                cut
            }
            None => cleaned,
        }
    }

    /// Clean block text and cut it at the block limit.
    fn block(&mut self, raw: &str, path: &str) -> String {
        let cleaned = clean_block_text(raw);
        match cut_block(&cleaned, self.caps.block_chars) {
            Some(cut) => {
                self.diagnostics.push(
                    DiagnosticKind::TextCut,
                    path,
                    format!("block text is cut at {} characters", self.caps.block_chars),
                );
                cut
            }
            None => cleaned,
        }
    }

    /// Walk node `node`. `siblings` holds the keys already taken in
    /// the container; `parent` is `None` for the root.
    fn node(
        &mut self,
        node: &Node<String>,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        siblings: &mut HashSet<String>,
    ) -> Result<Option<ValidNode<Icon>>, Refusal> {
        if self.refused.is_some() {
            return Ok(None);
        }
        if depth > self.caps.depth {
            return Err(too_deep(parent.unwrap_or("/"), depth, self.caps));
        }
        let kind = kind_name(node.kind());
        let placement = matches!(
            node.kind(),
            Kind::Inline(_) | Kind::Collection(_) | Kind::Split(_) | Kind::Detail(_)
        );
        if self.mode == Mode::ViewContent && placement {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!(
                    "{kind} cannot stand here: a view's inline and collection stand in vertical \
                     stacks only, items inside the collection, a split in the vertical \
                     stacks from the root and a detail as its second pane",
                ),
            ));
        }
        if self.mode == Mode::Content && LATER_KINDS.contains(&kind) {
            return Err(refuse(
                RefusalKind::LaterStep,
                format!(
                    "{kind} arrives with a later step and cannot be used in an inline view yet"
                ),
            ));
        }
        if self.mode == Mode::CellContent && !CELL_KINDS.contains(&kind) {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!(
                    "a grid's cell holds texts, icons, badges and times in stacks, not {kind:?}"
                ),
            ));
        }
        if self.mode == Mode::InlineContent {
            if LATER_KINDS.contains(&kind) {
                return Err(refuse(
                    RefusalKind::LaterStep,
                    format!(
                        "{kind} arrives with a later step and cannot be used in an inline view yet"
                    ),
                ));
            }
            if NOT_INLINE_KINDS.contains(&kind) {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{kind} cannot be placed inside an inline view"),
                ));
            }
        }
        let view_display = self.mode == Mode::ViewContent;
        if placement || (matches!(node.kind(), Kind::Empty(_) | Kind::Status(_)) && !view_display) {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!("{kind} cannot stand here"),
            ));
        }

        let Some((key, path)) = self.key_and_path(node.key(), parent, position, siblings) else {
            return Ok(None);
        };
        Ok(self.decode_kind(node, &path, depth).map(|kind| ValidNode {
            key,
            path,
            key_path: String::new(),
            state_taken: false,
            kind,
        }))
    }

    /// The cleaned key of a node and its path. `None` when the key is
    /// unusable or taken by an earlier sibling: the node is dropped, and
    /// the diagnostic is reported.
    fn key_and_path(
        &mut self,
        raw_key: Option<&str>,
        parent: Option<&str>,
        position: usize,
        siblings: &mut HashSet<String>,
    ) -> Option<(Option<String>, String)> {
        // A diagnostic needs the path before the key is known to be
        // good, so the path uses the cleaned key when it has one.
        let cleaned_key = raw_key.map(clean_text);
        let path = node_path(parent, cleaned_key.as_deref(), position);

        let key = match cleaned_key {
            None => None,
            Some(key) => {
                if key.is_empty() || is_blank(&key) || key.len() > self.caps.key_bytes {
                    self.diagnostics.push(
                        DiagnosticKind::KeyRejected,
                        &path,
                        "a key must be 1 to 128 bytes after cleaning, the node is dropped",
                    );
                    return None;
                }
                if !siblings.insert(key.clone()) {
                    self.diagnostics.push(
                        DiagnosticKind::DuplicateKey,
                        &path,
                        format!(
                            "the key {key:?} is used by an earlier sibling, the node is dropped"
                        ),
                    );
                    return None;
                }
                Some(key)
            }
        };
        Some((key, path))
    }

    /// The content of a node. `None` means a repair dropped it and has
    /// reported it, or a refusal was parked.
    fn decode_kind(
        &mut self,
        node: &Node<String>,
        path: &str,
        depth: usize,
    ) -> Option<ValidKind<Icon>> {
        Some(match node.kind() {
            Kind::Stack(stack) => ValidKind::Stack {
                axis: stack.axis,
                gap: stack.gap,
                align: stack.align,
                children: self.children(&stack.children, path, depth),
            },
            Kind::Group(group) => {
                let title = self.line(&group.title, path);
                if is_blank(&title) {
                    self.park(refuse(
                        RefusalKind::MissingLabel,
                        format!("{path}: a group needs a title a screen reader can name it by"),
                    ));
                    return None;
                }
                let children = self.children(&group.children, path, depth);
                if self.refused.is_some() {
                    return None;
                }
                if children.is_empty() {
                    self.diagnostics.push(
                        DiagnosticKind::EmptyGroup,
                        path,
                        "a group holds no child, it is dropped",
                    );
                    return None;
                }
                ValidKind::Group { title, children }
            }
            Kind::Divider(_) => ValidKind::Divider,
            Kind::Spacer(_) => ValidKind::Spacer,
            Kind::Text(text) => self.text(text, path),
            Kind::Icon(icon) => ValidKind::Icon {
                icon: Some(icon.icon.clone()),
                size: icon.size,
                tone: icon.tone,
                label: self.icon_label(icon.label.as_deref(), path),
            },
            Kind::Badge(badge) => ValidKind::Badge {
                label: self.line(&badge.label, path),
                tone: badge.tone,
            },
            Kind::Facts(facts) => ValidKind::Facts {
                facts: self.facts(&facts.facts, path),
            },
            Kind::Progress(progress) => ValidKind::Progress {
                label: self.line(&progress.label, path),
                fraction: progress
                    .fraction
                    .map(|fraction| self.fraction(fraction, path)),
            },
            Kind::Time(time) => {
                if !(0..=MAX_UNIX_SECONDS).contains(&time.unix_seconds) {
                    self.diagnostics.push(
                        DiagnosticKind::TimeOutOfRange,
                        path,
                        format!(
                            "{} seconds is outside 0 to {MAX_UNIX_SECONDS}, the node is dropped",
                            time.unix_seconds
                        ),
                    );
                    return None;
                }
                ValidKind::Time {
                    unix_seconds: time.unix_seconds,
                    style: time.style,
                }
            }
            Kind::Empty(empty) => ValidKind::Empty {
                title: self.line(&empty.title, path),
                description: empty
                    .description
                    .as_deref()
                    .map(|text| self.line(text, path)),
                icon: empty.icon.clone(),
            },
            Kind::Status(status) => {
                if self.status.is_some() {
                    self.park(refuse(
                        RefusalKind::MisplacedKind,
                        format!("{path}: a view has at most one status line"),
                    ));
                    return None;
                }
                let text = self.line(&status.text, path);
                self.status = Some(text.clone());
                ValidKind::Status { text }
            }
            Kind::Scroll(scroll) => {
                if node.key().is_none() {
                    self.park(refuse(
                        RefusalKind::MissingKey,
                        format!("{path}: a scroll needs a key, so the host can keep its position"),
                    ));
                    return None;
                }
                match self.node(&scroll.child, Some(path), 0, depth + 1, &mut HashSet::new()) {
                    Ok(Some(child)) => ValidKind::Scroll {
                        child: Box::new(child),
                    },
                    Ok(None) => return None,
                    Err(refusal) => {
                        self.park(refusal);
                        return None;
                    }
                }
            }
            Kind::Code(code) => ValidKind::Code {
                text: self.block(&code.text, path),
                wrap: code.wrap,
            },
            Kind::Markdown(markdown) => ValidKind::Markdown {
                source: self.block(&markdown.source, path),
            },
            Kind::Image(image) => self.image(image, path)?,
            // The mode checks of `node` refuse the placement kinds before
            // a walk reaches them, and a kind added later has no walk yet.
            _ => {
                self.park(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{path}: {} cannot stand here", kind_name(node.kind())),
                ));
                return None;
            }
        })
    }

    /// An image. Its alt text is structural, so an image without one
    /// refuses the tree. Past [`MAX_IMAGES`] sources in one tree an image
    /// keeps its place and draws the host's placeholder.
    fn image(&mut self, image: &ImageNode, path: &str) -> Option<ValidKind<Icon>> {
        let alt = match &image.alt {
            Alt::Decorative => None,
            Alt::Text(alt) => {
                let alt = self.line(alt, path);
                if is_blank(&alt) { None } else { Some(alt) }
            }
            _ => None,
        };
        if alt.is_none() && image.alt != Alt::Decorative {
            self.park(refuse(
                RefusalKind::MissingAlt,
                format!("{path}: an image needs an alt text or the decorative flag"),
            ));
            return None;
        }
        let fit = image.fit;
        let source = match &image.source {
            ImageRef::Asset(raw) => Some(clean_text(raw))
                .filter(|path| !is_blank(path))
                .map(ImageSource::Asset),
            ImageRef::Key(raw) | ImageRef::Bytes { key: raw, .. } => {
                usable_key(raw, self.caps).map(ImageSource::Key)
            }
            _ => None,
        };
        let Some(source) = source else {
            self.diagnostics.push(
                DiagnosticKind::BadPropertyValue,
                path,
                "an image's source is blank or its key unusable, it shows the placeholder",
            );
            return Some(ValidKind::Image {
                source: None,
                alt,
                fit,
            });
        };
        self.images += 1;
        let source = match self.images {
            count if count <= MAX_IMAGES => Some(source),
            count => {
                if count == MAX_IMAGES + 1 {
                    self.diagnostics.push(
                        DiagnosticKind::ImagesCut,
                        path,
                        format!("a tree shows {MAX_IMAGES} images, the rest show the placeholder"),
                    );
                }
                None
            }
        };
        Some(ValidKind::Image { source, alt, fit })
    }

    fn children(
        &mut self,
        nodes: &[Node<String>],
        path: &str,
        depth: usize,
    ) -> Vec<ValidNode<Icon>> {
        let limit = self.caps.container_children;
        let mut siblings = HashSet::new();
        let mut children = Vec::new();
        for (position, child) in nodes.iter().enumerate().take(limit) {
            match self.node(child, Some(path), position, depth + 1, &mut siblings) {
                Ok(Some(child)) => children.push(child),
                Ok(None) => {}
                Err(refusal) => {
                    self.refused = Some(refusal);
                    return Vec::new();
                }
            }
        }
        if nodes.len() > limit {
            let more = nodes.len() - limit;
            self.diagnostics.push(
                DiagnosticKind::ChildrenCut,
                path,
                format!("{more} children over the limit of {limit} are cut"),
            );
            children.push(ValidNode {
                key: None,
                // Keys escape `#` and unkeyed nodes stand as `#` and a
                // number, so no other node of the tree is named `#more`.
                path: if path == "/" {
                    "/#more".to_owned()
                } else {
                    format!("{path}/#more")
                },
                key_path: String::new(),
                state_taken: false,
                kind: ValidKind::Text {
                    content: format!("... {more} more"),
                    style: TextStyle::Caption,
                    tone: Tone::Muted,
                    highlights: Vec::new(),
                    max_lines: None,
                },
            });
        }
        children
    }

    fn text(&mut self, text: &torchsnap_gadget_ui::model::TextNode, path: &str) -> ValidKind<Icon> {
        let content = self.block(&text.content, path);

        let length = content.encode_utf16().count();
        let highlights: Vec<u32> = text
            .highlights
            .iter()
            .copied()
            .filter(|&offset| (offset as usize) < length)
            .collect();
        if highlights.len() != text.highlights.len() {
            self.diagnostics.push(
                DiagnosticKind::HighlightsDropped,
                path,
                "highlight offsets outside the text are dropped",
            );
        }

        let max_lines = match text.max_lines {
            Some(0) => {
                self.diagnostics.push(
                    DiagnosticKind::BadPropertyValue,
                    path,
                    "max-lines is 0, it must be at least 1",
                );
                None
            }
            lines => lines,
        };

        ValidKind::Text {
            content,
            style: text.style,
            tone: text.tone,
            highlights,
            max_lines,
        }
    }

    fn fraction(&mut self, fraction: f64, path: &str) -> f64 {
        let clamped = if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        };
        if clamped.to_bits() != fraction.to_bits() {
            self.diagnostics.push(
                DiagnosticKind::FractionClamped,
                path,
                format!("the fraction {fraction} is clamped to {clamped}"),
            );
        }
        clamped
    }

    fn facts(&mut self, facts: &[(String, FactValue)], path: &str) -> Vec<(String, FactValue)> {
        if facts.len() > self.caps.facts {
            self.diagnostics.push(
                DiagnosticKind::FactsCut,
                path,
                format!(
                    "{} facts, the first {} are kept",
                    facts.len(),
                    self.caps.facts
                ),
            );
        }
        let mut kept = Vec::new();
        for (label, value) in facts.iter().take(self.caps.facts) {
            let label = self.line(label, path);
            let value = match value {
                FactValue::Text(text) => FactValue::Text(self.line(text, path)),
                FactValue::Time {
                    unix_seconds,
                    style,
                } => {
                    if !(0..=MAX_UNIX_SECONDS).contains(unix_seconds) {
                        self.diagnostics.push(
                            DiagnosticKind::TimeOutOfRange,
                            path,
                            format!(
                                "{unix_seconds} seconds is outside 0 to {MAX_UNIX_SECONDS}, the fact is dropped"
                            ),
                        );
                        continue;
                    }
                    FactValue::Time {
                        unix_seconds: *unix_seconds,
                        style: *style,
                    }
                }
                other => other.clone(),
            };
            kept.push((label, value));
        }
        kept
    }

    /// An icon's spoken label, one line; a blank label leaves the icon
    /// decorative.
    fn icon_label(&mut self, label: Option<&str>, path: &str) -> Option<String> {
        let label = self.line(label?, path);
        (!is_blank(&label)).then_some(label)
    }
}

pub(crate) fn node_path(
    parent: Option<&str>,
    cleaned_key: Option<&str>,
    position: usize,
) -> String {
    let segment = match cleaned_key {
        Some(key) if !key.is_empty() => path_segment(key),
        _ => format!("#{position}"),
    };
    match parent {
        None if cleaned_key.is_some_and(|key| !key.is_empty()) => format!("/{segment}"),
        None => "/".to_owned(),
        Some("/") => format!("/{segment}"),
        Some(parent) => format!("{parent}/{segment}"),
    }
}

/// The path segment of a keyed node. A node without a key stands as `#`
/// and its position, so a key's `#`, the separator `/` and the escape
/// `%` itself are written as `%23`, `%2F` and `%25`: no key can spell the
/// path of another node, and the renderer keys node state by path.
fn path_segment(key: &str) -> String {
    let mut segment = String::with_capacity(key.len());
    for c in key.chars() {
        match c {
            '%' => segment.push_str("%25"),
            '/' => segment.push_str("%2F"),
            '#' => segment.push_str("%23"),
            c => segment.push(c),
        }
    }
    segment
}

/// A key after cleaning: 1 to 128 bytes, not blank.
pub(crate) fn usable_key(raw: &str, caps: &Caps) -> Option<String> {
    let cleaned = clean_text(raw);
    (!cleaned.is_empty() && !is_blank(&cleaned) && cleaned.len() <= caps.key_bytes)
        .then_some(cleaned)
}

// =========================================================
// The entry points that take a whole tree
// =========================================================

fn walker(caps: &Caps, mode: Mode) -> Walker<'_> {
    Walker {
        caps,
        mode,
        diagnostics: Diagnostics::default(),
        refused: None,
        status: None,
        images: 0,
    }
}

/// The counts and sizes of a tree, before anything is cleaned.
fn check_counts(root: &Node<String>, caps: &Caps) -> Result<(), Refusal> {
    check_nodes(root, caps)?;
    Tally::new(caps).node(root)
}

/// Check and decode a content tree: the nodes of the display
/// vocabulary below a root of any of its kinds.
pub fn validate_content(tree: &TreeJson, caps: &Caps) -> Result<Checked<ValidNode<Icon>>, Refusal> {
    let root: Node<Never> = decode(tree, "content", caps)?;
    let root = root.widen();
    check_counts(&root, caps)?;

    let mut walker = walker(caps, Mode::Content);
    let node = walker.node(&root, None, 0, 1, &mut HashSet::new());
    if let Some(refusal) = walker.refused.take() {
        return Err(refusal);
    }
    let mut node =
        node?.ok_or_else(|| refuse(RefusalKind::RootUnusable, "the root node cannot be used"))?;
    KeyPaths::default().assign(&mut node, &mut walker.diagnostics);
    Ok(walker.diagnostics.finish(node))
}

/// Check and decode a stats tree: one `ts.facts` node, each fact a row.
pub fn validate_stats(
    tree: &TreeJson,
    caps: &Caps,
) -> Result<Checked<Vec<(String, FactValue)>>, Refusal> {
    let root: Node<Never> = decode(tree, "stats", caps)?;
    let root = root.widen();
    check_counts(&root, caps)?;

    if !matches!(root.kind(), Kind::Facts(_)) {
        return Err(refuse(
            RefusalKind::WrongRoot,
            format!(
                "a stats tree is a ts.facts node, this root is {:?}",
                kind_name(root.kind())
            ),
        ));
    }
    let mut walker = walker(caps, Mode::Content);
    let node = walker.node(&root, None, 0, 1, &mut HashSet::new());
    if let Some(refusal) = walker.refused.take() {
        return Err(refusal);
    }
    match node?.map(|node| node.kind) {
        Some(ValidKind::Facts { facts }) => Ok(walker.diagnostics.finish(facts)),
        _ => Err(refuse(
            RefusalKind::RootUnusable,
            "the facts node cannot be used",
        )),
    }
}

/// Where the diagnostics of an inline root point: it has no place among
/// the paths of its content.
const INLINE_PATH: &str = "<inline>";

/// The highest inline score; larger values count as this one.
const MAX_INLINE_SCORE: u32 = 1_000;

/// Check and decode the tree of an inline view: its title, score and
/// actions and one content node.
pub fn validate_inline(
    tree: &TreeJson,
    caps: &Caps,
) -> Result<Checked<ValidInline<Icon>>, Refusal> {
    let scored: ScoredInline<String> = decode(tree, "inline", caps)?;
    let inline = &scored.inline;
    check_nodes_of(inline.wire_nodes(), caps)?;
    Tally::new(caps).inline(inline)?;

    let mut walker = walker(caps, Mode::Content);
    let path = INLINE_PATH;
    let Some(key) = usable_key(inline.key(), caps) else {
        return Err(refuse(
            RefusalKind::MissingKey,
            "an inline view needs a key of 1 to 128 bytes",
        ));
    };
    let title = walker.line(inline.title_text(), path);
    if is_blank(&title) {
        return Err(refuse(
            RefusalKind::BlankTitle,
            "an inline view needs a title that shows something",
        ));
    }
    walker.ignore_view_only(false, inline.actions(), path, false);
    let score = scored.score.min(MAX_INLINE_SCORE);
    let Some(actions) = walker.actions(inline.actions(), path, false) else {
        return Err(refuse(
            RefusalKind::ActionTooLarge,
            format!("an action command is over {} bytes", caps.action_payload),
        ));
    };

    walker.mode = Mode::InlineContent;
    let content = walker.node(&inline.content().widen(), None, 0, 1, &mut HashSet::new());
    if let Some(refusal) = walker.refused.take() {
        return Err(refusal);
    }
    let Some(mut content) = content? else {
        return Err(refuse(
            RefusalKind::InlineContent,
            "the content node of the inline view cannot be used",
        ));
    };
    KeyPaths::default().assign(&mut content, &mut walker.diagnostics);

    let natural = crate::height::estimate_valid_height(&content, &layout::HOST)
        + 2.0 * layout::HOST.frame_padding_y;
    if natural > layout::INLINE_MAX_HEIGHT {
        walker.diagnostics.push(
            DiagnosticKind::TallerThanFrame,
            path,
            format!(
                "the content is about {natural} points tall, the frame shows {} and clips the rest",
                layout::INLINE_MAX_HEIGHT
            ),
        );
    }

    let value = ValidInline {
        key,
        path: "/".to_owned(),
        title,
        score,
        actions,
        content,
    };
    Ok(walker.diagnostics.finish(value))
}

/// Check and decode the tree of a search response's rows, or of a
/// published catalog.
pub fn validate_results(
    tree: &TreeJson,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    validate_rows(tree, "results", caps)
}

/// The rows of a published catalog, which carry no score.
pub fn validate_catalog(
    tree: &TreeJson,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    validate_rows(tree, "catalog", caps)
}

fn validate_rows(
    tree: &TreeJson,
    root: &str,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    let results: Results<String> = decode(tree, root, caps)?;
    check_nodes_of(results.wire_nodes(), caps)?;
    let mut tally = Tally::new(caps);
    for row in &results.items {
        tally.item(&row.item)?;
    }

    let mut walker = walker(caps, Mode::Content);
    let mut keys = HashSet::new();
    let mut items = Vec::new();
    for (position, row) in results.items.iter().enumerate().take(caps.items) {
        let path = format!("/{position}");
        // The results root stands above its rows at depth 0.
        if let Some(item) =
            walker.item(&row.item, row.score.unwrap_or(0), &path, 1, &mut keys, None)?
        {
            items.push(item);
        }
    }
    if results.items.len() > caps.items {
        walker.diagnostics.push(
            DiagnosticKind::ChildrenCut,
            "/",
            format!(
                "{} rows over the limit of {} are cut",
                results.items.len() - caps.items,
                caps.items
            ),
        );
    }
    let cut = results.items.len().saturating_sub(caps.items);
    Ok(walker.diagnostics.finish(ValidResults { items, cut }))
}

// =========================================================
// Resolving what the checked tree keeps
// =========================================================

/// What a host makes of the icons and the highlights of a checked tree. It
/// runs once, after the last refusal, and only for what the tree keeps, so
/// a tree that is refused or an icon the walk dropped costs the host no
/// lookup.
pub trait Resolve {
    /// The icon a host draws.
    type Icon;

    /// The icon the host draws for `icon`; `None` leaves the node without
    /// one.
    fn icon(&mut self, icon: Icon) -> Option<Self::Icon>;

    /// The highlights of `text`, which the validator counts in UTF-16
    /// units, in the unit the host marks by.
    fn highlights(&mut self, _text: &str, offsets: Vec<u32>) -> Vec<u32> {
        offsets
    }
}

/// Leaves every icon as the gadget wrote it.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeepIcons;

impl Resolve for KeepIcons {
    type Icon = Icon;

    fn icon(&mut self, icon: Icon) -> Option<Icon> {
        Some(icon)
    }
}

/// Resolves each icon with a closure and leaves the highlights as they
/// are.
pub struct Icons<F, J> {
    resolve: F,
    // `J` is the closure's output, so the struct names it without holding one.
    icon: std::marker::PhantomData<fn() -> J>,
}

impl<F: FnMut(Icon) -> Option<J>, J> Icons<F, J> {
    pub fn new(resolve: F) -> Self {
        Self {
            resolve,
            icon: std::marker::PhantomData,
        }
    }
}

impl<F: FnMut(Icon) -> Option<J>, J> Resolve for Icons<F, J> {
    type Icon = J;

    fn icon(&mut self, icon: Icon) -> Option<J> {
        (self.resolve)(icon)
    }
}

/// Runs `resolve` over a checked tree, keeping its diagnostics.
pub(crate) fn resolve_view<R: Resolve>(
    checked: Checked<ValidView<Icon>>,
    resolve: &mut R,
) -> Checked<ValidView<R::Icon>> {
    checked.map(|view| {
        view.map_icons(&mut |icon| resolve.icon(icon))
            .map_highlights(&mut |text, offsets| resolve.highlights(text, offsets))
    })
}

/// [`resolve_view`] for an inline view.
pub(crate) fn resolve_inline<R: Resolve>(
    checked: Checked<ValidInline<Icon>>,
    resolve: &mut R,
) -> Checked<ValidInline<R::Icon>> {
    checked.map(|inline| {
        inline
            .map_icons(&mut |icon| resolve.icon(icon))
            .map_highlights(&mut |text, offsets| resolve.highlights(text, offsets))
    })
}

/// [`resolve_view`] for a content tree.
pub(crate) fn resolve_content<R: Resolve>(
    checked: Checked<ValidNode<Icon>>,
    resolve: &mut R,
) -> Checked<ValidNode<R::Icon>> {
    checked.map(|node| {
        node.map_icons(&mut |icon| resolve.icon(icon))
            .map_highlights(&mut |text, offsets| resolve.highlights(text, offsets))
    })
}

/// [`resolve_view`] for the rows of a search response. Their highlights
/// stay the UTF-16 positions the host scores with.
pub(crate) fn resolve_results<R: Resolve>(
    checked: Checked<ValidResults<Icon>>,
    resolve: &mut R,
) -> Checked<ValidResults<R::Icon>> {
    checked.map(|results| results.map_icons(&mut |icon| resolve.icon(icon)))
}

/// [`validate_view`], then the resolver over what the view keeps.
pub fn validate_view_with<R: Resolve>(
    tree: &TreeJson,
    caps: &Caps,
    resolve: &mut R,
) -> Result<Checked<ValidView<R::Icon>>, Refusal> {
    Ok(resolve_view(validate_view(tree, caps)?, resolve))
}

/// [`validate_inline`], then the resolver over what the inline keeps.
pub fn validate_inline_with<R: Resolve>(
    tree: &TreeJson,
    caps: &Caps,
    resolve: &mut R,
) -> Result<Checked<ValidInline<R::Icon>>, Refusal> {
    Ok(resolve_inline(validate_inline(tree, caps)?, resolve))
}

/// [`validate_content`], then the resolver over what the tree keeps.
pub fn validate_content_with<R: Resolve>(
    tree: &TreeJson,
    caps: &Caps,
    resolve: &mut R,
) -> Result<Checked<ValidNode<R::Icon>>, Refusal> {
    Ok(resolve_content(validate_content(tree, caps)?, resolve))
}

/// [`validate_results`], then the resolver over the icons of the rows it
/// keeps.
pub fn validate_results_with<R: Resolve>(
    tree: &TreeJson,
    caps: &Caps,
    resolve: &mut R,
) -> Result<Checked<ValidResults<R::Icon>>, Refusal> {
    Ok(resolve_results(validate_results(tree, caps)?, resolve))
}

// =========================================================
// Rows
// =========================================================

/// Where a row stands: in a search response, or in a view's collection,
/// whose path its own path starts with.
#[derive(Clone, Copy)]
struct InList<'p> {
    path: &'p str,
    /// The host filters the list with the matcher, so the gadget's
    /// highlights are dropped.
    matcher: bool,
    /// The items are cells of a grid, so they may have a cell.
    grid: bool,
}

/// The most accessories a row shows.
pub(crate) const MAX_ACCESSORIES: usize = 3;

impl Walker<'_> {
    /// The actions of an item or an inline. `None` when a command is over
    /// the payload cap: the caller decides whether that refuses the tree
    /// or drops the row.
    ///
    /// `destructive` reads each slot's destructive flag, which a view's
    /// stops and a search response's rows keep; a search's inline view
    /// passes `false`, and `ignore_view_only` reports its flags.
    fn actions(
        &mut self,
        actions: &Actions<String>,
        path: &str,
        destructive: bool,
    ) -> Option<Actions<String>> {
        let mut checked = Actions::new();
        for (slot, action) in actions.iter() {
            if action.command.len() > self.caps.action_payload {
                return None;
            }
            let label = action
                .label
                .as_deref()
                .map(|label| self.line(label, path))
                .filter(|label| !is_blank(label));
            let mut kept = match label {
                Some(label) => Action::labeled(label, action.command.clone()),
                None => Action::new(action.command.clone()),
            };
            kept.destructive = destructive && action.destructive;
            match slot {
                Slot::Primary => checked.primary = Some(kept),
                Slot::Secondary => checked.secondary = Some(kept),
                Slot::Copy => checked.copy = Some(kept),
                Slot::Reveal => checked.reveal = Some(kept),
                Slot::Delete => checked.delete = Some(kept),
                Slot::OpenSettings => checked.open_settings = Some(kept),
                // `Slot` is `non_exhaustive` for authors; a slot added
                // later has no place in `Actions` until it gets one here.
                _ => {}
            }
        }
        Some(checked)
    }

    /// Report what only a view's list draws when it reaches a search
    /// response: an item's accessories and cell. A result row keeps a
    /// slot's destructive flag, as the launcher can ask before it runs
    /// the action; a search's inline view does not, so there the flag
    /// counts as view-only too and the action runs as it would without it.
    fn ignore_view_only(
        &mut self,
        view_only: bool,
        actions: &Actions<String>,
        path: &str,
        keeps_destructive: bool,
    ) {
        let dropped_flag =
            !keeps_destructive && actions.iter().any(|(_, action)| action.destructive);
        if dropped_flag {
            self.diagnostics.push(
                DiagnosticKind::ViewOnly,
                path,
                "accessories, cells and destructive flags take effect only in a view, they are ignored here",
            );
        } else if view_only {
            self.diagnostics.push(
                DiagnosticKind::ViewOnly,
                path,
                "accessories and cells take effect only in a view, they are ignored here",
            );
        }
    }

    fn offsets(&mut self, given: &[u32], name: &str, text: &str, path: &str) -> Vec<u32> {
        let length = text.encode_utf16().count();
        let kept: Vec<u32> = given
            .iter()
            .copied()
            .filter(|&offset| (offset as usize) < length)
            .collect();
        if kept.len() != given.len() {
            self.diagnostics.push(
                DiagnosticKind::HighlightsDropped,
                path,
                format!("{name} offsets outside the text are dropped"),
            );
        }
        kept
    }

    /// One row, or `None` with a diagnostic for a row that cannot be used,
    /// as user data can be bad in ways code cannot prevent: a results tree
    /// drops it, a collection keeps an inert slot in its place. `list` is
    /// `None` for a search response's row.
    fn item(
        &mut self,
        item: &Item<String>,
        score: u32,
        position_path: &str,
        depth: usize,
        keys: &mut HashSet<String>,
        list: Option<InList<'_>>,
    ) -> Result<Option<ValidItem<Icon>>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(position_path, depth, self.caps));
        }
        let Some(key) = usable_key(item.key(), self.caps) else {
            self.diagnostics.push(
                DiagnosticKind::KeyRejected,
                position_path,
                "a row needs a key of 1 to 128 bytes after cleaning, the row is dropped",
            );
            return Ok(None);
        };
        let path = match list {
            None => format!("/{key}"),
            Some(InList { path: "/", .. }) => format!("/{}", path_segment(&key)),
            Some(InList { path: parent, .. }) => format!("{parent}/{}", path_segment(&key)),
        };
        if !keys.insert(key.clone()) {
            self.diagnostics.push(
                DiagnosticKind::DuplicateKey,
                &path,
                format!(
                    "the key {key:?} is used by an earlier row or the inline, the row is dropped"
                ),
            );
            return Ok(None);
        }

        let mut title = self.line(item.title_text(), &path);
        if is_blank(&title) {
            // A list's item with a good key is still something the user
            // can run, such as a clipboard entry of whitespace, so it stays
            // a stop and the host draws a placeholder title. A search row
            // has no such stop of its own and goes.
            if list.is_none() {
                self.diagnostics.push(
                    DiagnosticKind::MissingProperty,
                    &path,
                    "a row needs a title that shows something, the row is dropped",
                );
                return Ok(None);
            }
            self.diagnostics.push(
                DiagnosticKind::MissingProperty,
                &path,
                "an item needs a title that shows something, the host shows its placeholder",
            );
            title.clear();
        }
        if list.is_none() {
            let view_only = !item.accessory_list().is_empty() || item.cell_ref().is_some();
            self.ignore_view_only(view_only, item.actions(), &path, true);
        }
        // A view's item and a search's row both keep a destructive flag.
        let Some(actions) = self.actions(item.actions(), &path, true) else {
            self.diagnostics.push(
                DiagnosticKind::ActionTooLarge,
                &path,
                format!(
                    "an action command is over {} bytes, the row is dropped",
                    self.caps.action_payload
                ),
            );
            return Ok(None);
        };

        let subtitle = item.subtitle_text().map(|text| self.line(text, &path));
        let mut title_highlights = self.offsets(
            item.title_highlight_offsets(),
            "title-highlights",
            &title,
            &path,
        );
        let mut subtitle_highlights = self.offsets(
            item.subtitle_highlight_offsets(),
            "subtitle-highlights",
            subtitle.as_deref().unwrap_or_default(),
            &path,
        );
        if list.is_some_and(|list| list.matcher)
            && !(title_highlights.is_empty() && subtitle_highlights.is_empty())
        {
            self.diagnostics.push(
                DiagnosticKind::HighlightsDropped,
                &path,
                "the host's matcher highlights this list, the gadget's highlights are dropped",
            );
            title_highlights.clear();
            subtitle_highlights.clear();
        }
        let keywords = item
            .keyword_list()
            .iter()
            .map(|keyword| self.line(keyword, &path))
            .collect();
        let icon = item.icon_ref().cloned();
        let accessories = match list {
            Some(_) => self.accessories(item.accessory_list(), &path),
            None => Vec::new(),
        };
        let cell = match (list, item.cell_ref()) {
            (Some(InList { grid: true, .. }), Some(cell)) => {
                self.cell(&cell.content().widen(), &path, depth + 1)?
            }
            (Some(_), Some(_)) => {
                self.diagnostics.push(
                    DiagnosticKind::MisplacedKind,
                    &path,
                    "a list's row has no cell, the cell is dropped",
                );
                None
            }
            _ => None,
        };

        Ok(Some(ValidItem {
            key,
            path,
            title,
            subtitle,
            score,
            title_highlights,
            subtitle_highlights,
            keywords,
            icon,
            accessories,
            cell,
            actions,
        }))
    }

    /// The cell of a grid's item: leaves in stacks, walked as content
    /// without actions. Any other kind refuses the tree, as only code puts
    /// it there.
    fn cell(
        &mut self,
        content: &Node<String>,
        item: &str,
        depth: usize,
    ) -> Result<Option<ValidNode<Icon>>, Refusal> {
        let path = format!("{item}/#cell");
        let mode = std::mem::replace(&mut self.mode, Mode::CellContent);
        let cell = self.node(content, Some(&path), 0, depth, &mut HashSet::new());
        self.mode = mode;
        if let Some(refusal) = self.refused.take() {
            return Err(refusal);
        }
        cell
    }

    /// The accessories a view's row names, at most three.
    fn accessories(&mut self, accessories: &[Accessory], path: &str) -> Vec<ValidAccessory<Icon>> {
        let mut kept = Vec::new();
        let mut over = 0;
        for accessory in accessories {
            let accessory = match accessory {
                Accessory::Text(text) => ValidAccessory::Text(self.line(text, path)),
                Accessory::Time { unix_seconds } => {
                    if !(0..=MAX_UNIX_SECONDS).contains(unix_seconds) {
                        self.diagnostics.push(
                            DiagnosticKind::TimeOutOfRange,
                            path,
                            format!(
                                "{unix_seconds} seconds is outside 0 to {MAX_UNIX_SECONDS}, the accessory is dropped"
                            ),
                        );
                        continue;
                    }
                    ValidAccessory::Time {
                        unix_seconds: *unix_seconds,
                    }
                }
                Accessory::Badge { label, tone } => ValidAccessory::Badge {
                    label: self.line(label, path),
                    tone: *tone,
                },
                Accessory::Icon { icon, label, .. } => ValidAccessory::Icon {
                    icon: Some(icon.clone()),
                    label: self.icon_label(label.as_deref(), path),
                },
                _ => continue,
            };
            if kept.len() == MAX_ACCESSORIES {
                over += 1;
                continue;
            }
            kept.push(accessory);
        }
        if over > 0 {
            self.diagnostics.push(
                DiagnosticKind::ChildrenCut,
                path,
                format!("a row shows {MAX_ACCESSORIES} accessories, {over} more are dropped"),
            );
        }
        kept
    }
}

// =========================================================
// Views: the placement pass
// =========================================================

/// Where a node stands: below `parent` at `position`, `depth` levels down.
#[derive(Clone, Copy)]
struct Here<'p> {
    parent: Option<&'p str>,
    position: usize,
    depth: usize,
}

/// What the placement pass has found so far, in tree order.
#[derive(Default)]
struct ViewParts {
    header: Vec<ValidNode<Icon>>,
    inline: Option<ValidInline<Icon>>,
    between: Vec<ValidNode<Icon>>,
    collection: Option<ValidCollection<Icon>>,
    footer: Vec<ValidNode<Icon>>,
    split: Option<ValidSplit<Icon>>,
    /// While the split's first pane is placed.
    in_split: bool,
}

impl ViewParts {
    /// Where a display node goes: before the inline and the collection,
    /// between the two, or after both.
    fn display(&mut self, node: ValidNode<Icon>) {
        match (&self.inline, &self.collection) {
            (None, None) => self.header.push(node),
            (Some(_), None) => self.between.push(node),
            (_, Some(_)) => self.footer.push(node),
        }
    }
}

/// Whether a stack lays its children out one below the other.
fn is_vertical_stack(node: &Node<String>) -> bool {
    matches!(node.kind(), Kind::Stack(stack) if stack.axis == torchsnap_gadget_ui::model::Axis::Vertical)
}

/// Whether the inline or the collection stands anywhere below `node`.
fn holds_placement(node: &Node<String>) -> bool {
    match node.kind() {
        Kind::Inline(_) | Kind::Collection(_) | Kind::Split(_) => true,
        Kind::Stack(stack) => stack.children.iter().any(holds_placement),
        Kind::Group(group) => group.children.iter().any(holds_placement),
        Kind::Scroll(scroll) => holds_placement(&scroll.child),
        Kind::Detail(detail) => detail.content.as_deref().is_some_and(holds_placement),
        _ => false,
    }
}

impl Walker<'_> {
    /// Place `node` of a view. Vertical stacks that hold the inline
    /// or the collection are taken apart, so their children are placed in
    /// order; every other node is a display node and goes through the walk.
    fn place(
        &mut self,
        node: &Node<String>,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<(), Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(parent.unwrap_or("/"), depth, self.caps));
        }
        // The split takes the room its content above leaves, so nothing
        // has a place after it.
        if view.split.is_some() && !view.in_split {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "nothing stands after a view's split, which takes the rest of the room",
            ));
        }
        match node.kind() {
            Kind::Inline(inline) => {
                let here = Here {
                    parent,
                    position,
                    depth,
                };
                self.place_inline(node, inline, here, siblings, view)
            }
            Kind::Collection(collection) => {
                let here = Here {
                    parent,
                    position,
                    depth,
                };
                self.place_collection(node, collection, here, siblings, view)
            }
            Kind::Split(split) => {
                let here = Here {
                    parent,
                    position,
                    depth,
                };
                self.place_split(node, split, here, siblings, view)
            }
            Kind::Stack(stack) if is_vertical_stack(node) && holds_placement(node) => {
                let Some((_, path)) = self.key_and_path(node.key(), parent, position, siblings)
                else {
                    return self.dropped_root(parent);
                };
                let limit = self.caps.container_children;
                let mut inner = HashSet::new();
                for (position, child) in stack.children.iter().enumerate().take(limit) {
                    self.place(child, Some(&path), position, depth + 1, &mut inner, view)?;
                }
                if stack.children.len() > limit {
                    self.diagnostics.push(
                        DiagnosticKind::ChildrenCut,
                        &path,
                        format!(
                            "{} children over the limit of {limit} are cut",
                            stack.children.len() - limit
                        ),
                    );
                }
                Ok(())
            }
            _ => {
                let walked = self.node(node, parent, position, depth, siblings)?;
                if let Some(refusal) = self.refused.take() {
                    return Err(refusal);
                }
                match walked {
                    Some(node) => {
                        view.display(node);
                        Ok(())
                    }
                    None => self.dropped_root(parent),
                }
            }
        }
    }

    fn dropped_root(&self, parent: Option<&str>) -> Result<(), Refusal> {
        match parent {
            None => Err(refuse(
                RefusalKind::RootUnusable,
                "the root node cannot be used",
            )),
            Some(_) => Ok(()),
        }
    }

    /// The view's split: at the root or in the vertical stacks below it,
    /// the last thing of the view. What stands before it (display nodes
    /// and the inline) takes its natural height across the whole width;
    /// the first pane is placed as a root without a split is, the second
    /// is a detail beside the collection or display content.
    fn place_split(
        &mut self,
        node: &Node<String>,
        split: &torchsnap_gadget_ui::model::SplitNode<String>,
        here: Here<'_>,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<(), Refusal> {
        let Here {
            parent,
            position,
            depth,
        } = here;
        if view.in_split {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "a view has at most one split",
            ));
        }
        // The collection scrolls in the split's first pane; one above the
        // split would be a second region that scrolls with the same keys.
        if view.collection.is_some() {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "a view's collection stands in its split's first pane, not above it",
            ));
        }
        let Some((_, path)) = self.key_and_path(node.key(), parent, position, siblings) else {
            return Ok(());
        };
        let above = Above {
            header: view.header.len(),
            inline: view.inline.is_some(),
            between: view.between.len(),
        };

        view.in_split = true;
        let placed = self.place(
            &split.first,
            Some(&path),
            0,
            depth + 1,
            &mut HashSet::new(),
            view,
        );
        view.in_split = false;
        placed?;
        let second = if let Kind::Detail(detail) = split.second.kind() {
            if view.collection.is_none() {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{path}: a detail stands beside the collection whose item it shows"),
                ));
            }
            ValidPane::Detail(self.detail(&split.second, detail, &path, depth + 1)?)
        } else {
            let content = self.node(
                &split.second,
                Some(&path),
                1,
                depth + 1,
                &mut HashSet::new(),
            )?;
            if let Some(refusal) = self.refused.take() {
                return Err(refusal);
            }
            // A second pane that cannot be used leaves the first alone.
            let Some(content) = content else {
                return Ok(());
            };
            ValidPane::Content(content)
        };
        view.split = Some(ValidSplit {
            path,
            share: split.share,
            above,
            second,
        });
        Ok(())
    }

    /// The detail pane of a split. A detail that cannot be used shows the
    /// host's loading placeholder.
    fn detail(
        &mut self,
        node: &Node<String>,
        detail: &DetailNode<String>,
        split: &str,
        depth: usize,
    ) -> Result<ValidDetail<Icon>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(split, depth, self.caps));
        }
        let Some((_, path)) = self.key_and_path(node.key(), Some(split), 1, &mut HashSet::new())
        else {
            return Ok(ValidDetail {
                path: format!("{split}/#1"),
                for_key: None,
                content: None,
            });
        };
        let for_key = detail
            .for_key
            .as_deref()
            .and_then(|key| usable_key(key, self.caps));
        let content = match &detail.content {
            None => None,
            Some(content) => {
                let content = self.node(content, Some(&path), 0, depth + 1, &mut HashSet::new())?;
                if let Some(refusal) = self.refused.take() {
                    return Err(refusal);
                }
                content
            }
        };
        Ok(ValidDetail {
            path,
            for_key,
            content,
        })
    }

    fn place_inline(
        &mut self,
        node: &Node<String>,
        inline: &Inline<String>,
        here: Here<'_>,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<(), Refusal> {
        let Here {
            parent,
            position,
            depth,
        } = here;
        if view.collection.is_some() {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "a view's inline stands before its collection",
            ));
        }
        if view.inline.is_some() {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "a view has at most one inline",
            ));
        }
        let Some((key, path)) = self.key_and_path(node.key(), parent, position, siblings) else {
            return Ok(());
        };
        let Some(key) = key else {
            return Err(refuse(
                RefusalKind::MissingKey,
                format!("{path}: an inline needs a key of 1 to 128 bytes"),
            ));
        };
        let title = self.line(inline.title_text(), &path);
        if is_blank(&title) {
            return Err(refuse(
                RefusalKind::BlankTitle,
                format!("{path}: an inline needs a title that shows something"),
            ));
        }
        let Some(actions) = self.actions(inline.actions(), &path, true) else {
            return Err(refuse(
                RefusalKind::ActionTooLarge,
                format!(
                    "{path}: an action command is over {} bytes",
                    self.caps.action_payload
                ),
            ));
        };

        self.mode = Mode::InlineContent;
        let content = self.node(
            &inline.content().widen(),
            Some(&path),
            0,
            depth + 1,
            &mut HashSet::new(),
        );
        self.mode = Mode::ViewContent;
        if let Some(refusal) = self.refused.take() {
            return Err(refusal);
        }
        let Some(content) = content? else {
            return Err(refuse(
                RefusalKind::InlineContent,
                "the content node of the inline view cannot be used",
            ));
        };
        let natural = crate::height::estimate_valid_height(&content, &layout::HOST)
            + 2.0 * layout::HOST.frame_padding_y;
        if natural > layout::INLINE_MAX_HEIGHT {
            self.diagnostics.push(
                DiagnosticKind::TallerThanFrame,
                &path,
                format!(
                    "the content is about {natural} points tall, the frame shows {} and clips the rest",
                    layout::INLINE_MAX_HEIGHT
                ),
            );
        }
        view.inline = Some(ValidInline {
            key,
            path,
            title,
            score: 0,
            actions,
            content,
        });
        Ok(())
    }

    fn place_collection(
        &mut self,
        node: &Node<String>,
        collection: &CollectionNode<String>,
        here: Here<'_>,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<(), Refusal> {
        let Here {
            parent,
            position,
            depth,
        } = here;
        if view.collection.is_some() {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "a view has at most one collection",
            ));
        }
        let Some((_, path)) = self.key_and_path(node.key(), parent, position, siblings) else {
            return Ok(());
        };
        let label = self.line(&collection.label, &path);
        if is_blank(&label) {
            return Err(refuse(
                RefusalKind::MissingLabel,
                format!("{path}: a collection needs a label a screen reader can name it by"),
            ));
        }
        let filter = if collection.matcher.is_some() {
            Filter::Matcher
        } else {
            Filter::Gadget
        };
        // Highlights are the host matcher's to set, unless the matcher ran
        // where the list was built and set them already.
        let matcher_applied = collection.matcher_applied;
        let layout = collection.layout;
        let in_list = InList {
            path: &path,
            matcher: filter == Filter::Matcher && !matcher_applied,
            grid: matches!(layout, CollectionLayout::Grid(..)),
        };

        // The inline and the items are stops of one selection, so an
        // item may not take the inline's key.
        let mut keys: HashSet<String> = view
            .inline
            .iter()
            .map(|inline| inline.key.clone())
            .collect();
        // The collection names the total of the whole list and where its
        // items start in it, so a window and a whole list read the same.
        let (mut total, offset) = self.window(collection, &path)?;
        // A list that reaches the end of the whole list holds what is left
        // when the cap cuts its items, so a section that starts past the
        // cut is empty and dropped; a window in the middle keeps the
        // total of the whole list.
        let cut_items = collection.items.len().saturating_sub(self.caps.items);
        if offset as usize + collection.items.len() == total as usize {
            total -= cut_items as u32;
        }
        let table = self.section_table(collection, total as usize, &path)?;
        let mut items = Vec::new();
        let mut cut = 0usize;
        for (position, item) in collection.items.iter().enumerate() {
            if items.len() == self.caps.items {
                cut += 1;
                continue;
            }
            // An item that cannot be used keeps its index, so the indices
            // of the items after it and of the section table stay true.
            let slot = self
                .item(
                    item,
                    0,
                    &format!("{path}/#{position}"),
                    depth + 1,
                    &mut keys,
                    Some(in_list),
                )?
                .map_or(ValidSlot::Inert, |item| ValidSlot::Item(Box::new(item)));
            items.push(slot);
        }
        if cut > 0 {
            self.diagnostics.push(
                DiagnosticKind::ChildrenCut,
                &path,
                format!("{cut} items over the limit of {} are cut", self.caps.items),
            );
        }

        // Each run starts with its title and the index of its first item in
        // the whole list; in a list sent whole, a section that starts past
        // the cut holds no item.
        let mut starts: Vec<(Option<String>, usize)> = vec![(None, 0)];
        starts.extend(
            table
                .into_iter()
                .map(|(title, first)| (Some(title), first.min(total as usize))),
        );
        let mut sections = Vec::new();
        for (run, (title, first)) in starts.iter().enumerate() {
            let end = starts
                .get(run + 1)
                .map_or(total as usize, |(_, next)| *next);
            if *first == end {
                if let Some(title) = title {
                    self.diagnostics.push(
                        DiagnosticKind::EmptySection,
                        &path,
                        format!("the section {title:?} holds no item, it is dropped"),
                    );
                }
                continue;
            }
            sections.push(SectionRun {
                title: title.clone(),
                items: *first..end,
            });
        }

        let initial = collection.initial.as_deref().map(clean_text);
        let initial = match initial {
            Some(initial)
                if items
                    .iter()
                    .any(|slot| slot.item().is_some_and(|item| item.key == initial)) =>
            {
                Some(initial)
            }
            Some(initial) => {
                self.diagnostics.push(
                    DiagnosticKind::BadPropertyValue,
                    &path,
                    format!("initial names {initial:?}, which no item has, it is ignored"),
                );
                None
            }
            None => None,
        };
        let empty = match &collection.empty {
            Some(empty) => self.empty(empty, collection.empty_action.as_ref(), &path, depth + 1)?,
            None => None,
        };

        let selected_index = self.index(collection.selected_index, "selected-index", total, &path);
        let select_index = self.index(collection.select_index, "select-index", total, &path);
        let initial_index = self.index(collection.initial_index, "initial-index", total, &path);

        view.collection = Some(ValidCollection {
            path,
            label,
            items,
            total,
            offset,
            sections,
            empty,
            initial,
            initial_index,
            selected_index,
            select_index,
            filter,
            loading: collection.loading,
            layout,
            matcher_applied,
            no_matches: collection.no_matches,
        });
        Ok(())
    }

    /// The total and the offset of a collection. A window its items do not
    /// fit refuses the tree, as only code can get it wrong.
    fn window(
        &mut self,
        collection: &CollectionNode<String>,
        path: &str,
    ) -> Result<(u32, u32), Refusal> {
        let offset = collection.offset;
        let sent = collection.items.len();
        // A list without a total is sent whole. An offset without a total
        // is no whole list.
        let total = match collection.total {
            Some(total) => total,
            None if offset == 0 => u32::try_from(sent).unwrap_or(u32::MAX),
            None => 0,
        };
        if u64::from(offset) + sent as u64 > u64::from(total) {
            return Err(refuse(
                RefusalKind::Window,
                format!("{path}: {sent} items from item {offset} do not fit a list of {total}"),
            ));
        }
        Ok((total, offset))
    }

    /// An index of a collection, kept when it names an item of the whole
    /// list.
    fn index(&mut self, raw: Option<u32>, name: &str, total: u32, path: &str) -> Option<u32> {
        let index = raw?;
        if index < total {
            return Some(index);
        }
        self.diagnostics.push(
            DiagnosticKind::BadPropertyValue,
            path,
            format!("{name} names item {index} of a list of {total}, it is ignored"),
        );
        None
    }

    /// The titled sections of a collection, as the title and the index of
    /// the first item of each, in order. `sent` is the number of items of
    /// the whole list. A table that does not fit the items refuses the tree,
    /// as only code can get it wrong; a section with a blank title is
    /// dropped, and its items join the section before it.
    fn section_table(
        &mut self,
        collection: &CollectionNode<String>,
        sent: usize,
        path: &str,
    ) -> Result<Vec<(String, usize)>, Refusal> {
        let mut table = Vec::with_capacity(collection.sections.len());
        let mut previous = 0;
        for section in &collection.sections {
            let first = section.first as usize;
            if !(previous..=sent).contains(&first) {
                return Err(refuse(
                    RefusalKind::SectionTable,
                    format!(
                        "{path}: a section starts at item {first}, before the section above it \
                         or past the {sent} items"
                    ),
                ));
            }
            previous = first;
            let title = self.line(&section.title, path);
            if is_blank(&title) {
                self.diagnostics.push(
                    DiagnosticKind::MissingProperty,
                    path,
                    "a section needs a title that shows something, it is dropped and its items \
                     join the section above",
                );
                continue;
            }
            table.push((title, first));
        }
        let merged = torchsnap_gadget_ui::model::merge_sections(&mut table, self.caps.sections);
        if merged > 0 {
            self.diagnostics.push(
                DiagnosticKind::SectionsMerged,
                path,
                format!(
                    "{merged} sections over the limit of {} join the last section kept",
                    self.caps.sections
                ),
            );
        }
        Ok(table)
    }

    /// A collection's empty state, with the action Enter runs.
    fn empty(
        &mut self,
        empty: &EmptyNode,
        action: Option<&Action<String>>,
        collection: &str,
        depth: usize,
    ) -> Result<Option<ValidEmpty<Icon>>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(collection, depth, self.caps));
        }
        let path = if collection == "/" {
            "/#empty".to_owned()
        } else {
            format!("{collection}/#empty")
        };
        let title = self.line(&empty.title, &path);
        if is_blank(&title) {
            self.diagnostics.push(
                DiagnosticKind::MissingProperty,
                &path,
                "an empty state needs a title that shows something, it is dropped",
            );
            return Ok(None);
        }
        let mut actions = Actions::new();
        actions.primary = action.cloned();
        let Some(mut actions) = self.actions(&actions, &path, true) else {
            return Err(refuse(
                RefusalKind::ActionTooLarge,
                format!(
                    "{path}: an action command is over {} bytes",
                    self.caps.action_payload
                ),
            ));
        };
        let action = actions.primary.take();
        if action.as_ref().is_some_and(|action| action.label.is_none()) {
            return Err(refuse(
                RefusalKind::MissingLabel,
                format!("{path}: the empty state's action needs a label"),
            ));
        }
        Ok(Some(ValidEmpty {
            title,
            description: empty
                .description
                .as_deref()
                .map(|text| self.line(text, &path)),
            icon: empty.icon.clone(),
            action,
        }))
    }
}

/// Check and decode a view's tree: display nodes, at most one inline
/// before at most one collection, each standing only in vertical stacks,
/// and at most one status line.
pub fn validate_view(tree: &TreeJson, caps: &Caps) -> Result<Checked<ValidView<Icon>>, Refusal> {
    let root: Node<String> = decode(tree, "view", caps)?;
    check_counts(&root, caps)?;

    let mut walker = walker(caps, Mode::ViewContent);
    let mut parts = ViewParts::default();
    walker.place(&root, None, 0, 1, &mut HashSet::new(), &mut parts)?;
    if let Some(refusal) = walker.refused.take() {
        return Err(refusal);
    }
    let status = walker.status.take();
    let ViewParts {
        mut header,
        mut inline,
        mut between,
        mut collection,
        mut footer,
        mut split,
        in_split: _,
    } = parts;
    // In tree order, so the earlier of two stateful nodes keeps its state.
    let mut key_paths = KeyPaths::default();
    for node in &mut header {
        key_paths.assign(node, &mut walker.diagnostics);
    }
    if let Some(inline) = &mut inline {
        key_paths.assign(&mut inline.content, &mut walker.diagnostics);
    }
    for node in &mut between {
        key_paths.assign(node, &mut walker.diagnostics);
    }
    if let Some(collection) = &mut collection {
        for item in collection.items.iter_mut().filter_map(ValidSlot::item_mut) {
            if let Some(cell) = &mut item.cell {
                key_paths.assign(cell, &mut walker.diagnostics);
            }
        }
    }
    for node in &mut footer {
        key_paths.assign(node, &mut walker.diagnostics);
    }
    if let Some(split) = &mut split {
        match &mut split.second {
            ValidPane::Detail(detail) => {
                if let Some(content) = &mut detail.content {
                    key_paths.assign(content, &mut walker.diagnostics);
                }
            }
            ValidPane::Content(node) => key_paths.assign(node, &mut walker.diagnostics),
        }
    }
    Ok(walker.diagnostics.finish(ValidView {
        header,
        inline,
        between,
        collection,
        footer,
        status,
        split,
    }))
}

// =========================================================
// Key paths
//
// The host keeps a node's state (a scroll offset, the focused link of
// markdown) by its key path, not by its positional path, so a sibling
// that a `.when(..)` adds before it does not reset the state. The last
// pass of the validator gives every node its key path, in tree order, and
// takes the state identity of a stateful node whose key path an earlier
// one holds.
// =========================================================

#[derive(Default)]
struct KeyPaths {
    /// How many nodes without a key each parent had so far, by the
    /// parent's positional path.
    unkeyed: HashMap<String, usize>,
    /// The key paths stateful nodes hold.
    stateful: HashSet<String>,
}

impl KeyPaths {
    fn assign(&mut self, node: &mut ValidNode<Icon>, diagnostics: &mut Diagnostics) {
        let (parent, _) = node.path.rsplit_once('/').unwrap_or(("", ""));
        // The positional path names a keyed ancestor by its escaped key and
        // one without a key by `#n`, which the key path leaves out.
        let mut key_path: String = parent
            .split('/')
            .filter(|segment| !segment.is_empty() && !segment.starts_with('#'))
            .flat_map(|segment| ["/", segment])
            .collect();
        match &node.key {
            Some(key) => {
                key_path.push('/');
                key_path.push_str(&path_segment(key));
            }
            None if node.path == "/" => key_path.push('/'),
            None => {
                let count = self.unkeyed.entry(parent.to_owned()).or_default();
                key_path.push_str(&format!("/#{count}"));
                *count += 1;
            }
        }
        node.key_path = key_path;
        if node.state_key().is_some() && !self.stateful.insert(node.key_path.clone()) {
            node.state_taken = true;
            diagnostics.push(
                DiagnosticKind::StateKeyTaken,
                &node.path,
                format!(
                    "an earlier node has the key path {:?}, so the host keeps no state for this one; give it a key of its own",
                    node.key_path
                ),
            );
        }
        let children: Vec<&mut ValidNode<Icon>> = match &mut node.kind {
            ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
                children.iter_mut().collect()
            }
            ValidKind::Scroll { child } => vec![&mut **child],
            _ => Vec::new(),
        };
        for child in children {
            self.assign(child, diagnostics);
        }
    }
}
