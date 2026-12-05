// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks a wire table against the host's rules and decodes it.
//!
//! The passes run cheapest first and any refusal ends the call: counts
//! and sizes before any walk, then the wire rules, then one walk from
//! the root that decodes each node, cleans its text and repairs what
//! user data can break. Structural rules refuse the tree; data rules
//! repair it.

use std::collections::{HashMap, HashSet};

use crate::report::{Caps, Checked, DiagnosticKind, Diagnostics, Refusal, RefusalKind};
use crate::valid::{
    ImageSource, ValidAccessory, ValidInline, ValidItem, ValidKind, ValidNode, ValidResults,
};
use crate::valid_view::{
    Above, Filter, SectionRun, ValidCollection, ValidDetail, ValidEmpty, ValidPane, ValidSlot,
    ValidSplit, ValidView,
};
use crate::vocabulary::{self, HOST_LEVEL, KindDef, PropType};
use torchsnap_gadget_ui::geometry::CollectionLayout;
use torchsnap_gadget_ui::model::{FactValue, TextStyle, TimeStyle, Tone};

use torchsnap_gadget_ui::model::declare::Filter as DeclaredFilter;
use torchsnap_gadget_ui::model::declare::{
    BadgeProps, CodeProps, CollectionProps, DetailProps, EmptyProps, FactsProps, GroupProps,
    IconProps, ImageProps, InlineProps, ItemProps, Layout, MarkdownProps, ProgressProps,
    SplitProps, StackProps, StatusProps, TextProps, TimeProps,
};
use torchsnap_gadget_ui::model::from_props;
use torchsnap_gadget_ui::model::{clean_block_text, clean_text, cut_graphemes, is_blank};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Action, Actions, Icon, Prop, Slot, Value, layout};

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

fn value_text_bytes(value: &Value) -> usize {
    match value {
        Value::Text(text) => text.len(),
        Value::Texts(texts) => texts.iter().map(String::len).sum(),
        _ => 0,
    }
}

/// The properties of a collection's section table. Sections over the cap
/// join the last one kept instead of refusing the tree, so these lists are
/// bounded only by the whole tree's list elements.
const SECTION_TABLE: [&str; 2] = ["section-titles", "section-firsts"];

/// Refuses a list property longer than the cap of one list, and returns
/// its length for the cap of the whole tree. A section table's lists count
/// only toward the whole tree.
fn check_list_length(name: &str, value: &Value, caps: &Caps, at: &str) -> Result<usize, Refusal> {
    let length = match value {
        Value::Ints(list) => list.len(),
        Value::Floats(list) => list.len(),
        Value::Texts(list) => list.len(),
        Value::Nodes(list) => list.len(),
        _ => 0,
    };
    if length > caps.list_elements && !SECTION_TABLE.contains(&name) {
        return Err(refuse(
            RefusalKind::ListTooLong,
            format!(
                "{at}: a list property has {length} elements, the limit is {}",
                caps.list_elements
            ),
        ));
    }
    Ok(length)
}

fn check_list_total(total: usize, caps: &Caps) -> Result<(), Refusal> {
    if total > caps.tree_list_elements {
        return Err(refuse(
            RefusalKind::TooManyListElements,
            format!(
                "the list properties of the tree hold more than {} elements together",
                caps.tree_list_elements
            ),
        ));
    }
    Ok(())
}

/// Sizes that can be read without walking: node count, string bytes,
/// property counts, list lengths. Nothing is cleaned or copied here.
fn check_counts(wire: &WireTree, caps: &Caps) -> Result<(), Refusal> {
    if wire.nodes.is_empty() {
        return Err(refuse(RefusalKind::EmptyTable, "the node table is empty"));
    }
    if wire.nodes.len() > caps.nodes {
        let counts = format!("{} nodes, the limit is {}", wire.nodes.len(), caps.nodes);
        let detail = match node_past_the_limit(wire, caps) {
            Some(path) => format!(
                "{path}: node number {} of the table brings the tree past its limit, {counts}",
                caps.nodes + 1
            ),
            None => counts,
        };
        return Err(refuse(RefusalKind::TooManyNodes, detail));
    }
    let mut text_bytes = 0usize;
    let mut list_elements = 0usize;
    for prop in &wire.props {
        if matches!(prop.value, Value::Nodes(_)) {
            return Err(refuse(
                RefusalKind::TreePropertyHoldsNodes,
                format!("the tree property {:?} holds node references", prop.name),
            ));
        }
        if matches!(prop.value, Value::Data(_)) {
            return Err(refuse(
                RefusalKind::DataNotSupported,
                format!("the tree property {:?} holds binary data", prop.name),
            ));
        }
        list_elements += check_list_length(&prop.name, &prop.value, caps, "the tree")?;
        text_bytes += prop.name.len() + value_text_bytes(&prop.value);
    }
    check_list_total(list_elements, caps)?;

    for (index, node) in wire.nodes.iter().enumerate() {
        let at = format!("node {index}");
        if node.kind.len() > caps.kind_bytes {
            return Err(refuse(
                RefusalKind::KindTooLong,
                format!(
                    "{at}: a kind of {} bytes, the limit is {}",
                    node.kind.len(),
                    caps.kind_bytes
                ),
            ));
        }
        if let Some(key) = &node.key {
            if key.len() > caps.raw_key_bytes {
                return Err(refuse(
                    RefusalKind::KeyTooLong,
                    format!(
                        "{at}: a key of {} bytes, the limit before cleaning is {}",
                        key.len(),
                        caps.raw_key_bytes
                    ),
                ));
            }
            text_bytes += key.len();
        }
        if node.props.len() > caps.props_per_node {
            return Err(refuse(
                RefusalKind::TooManyProperties,
                format!(
                    "{at}: {} properties, the limit is {}",
                    node.props.len(),
                    caps.props_per_node
                ),
            ));
        }
        text_bytes += node.kind.len();
        for prop in &node.props {
            if matches!(prop.value, Value::Data(_)) {
                return Err(refuse(
                    RefusalKind::DataNotSupported,
                    format!("{at}: the property {:?} holds binary data", prop.name),
                ));
            }
            list_elements += check_list_length(&prop.name, &prop.value, caps, &at)?;
            text_bytes += prop.name.len() + value_text_bytes(&prop.value);
        }
        check_list_total(list_elements, caps)?;
        if text_bytes > caps.tree_text_bytes {
            return Err(refuse(
                RefusalKind::TooMuchText,
                format!(
                    "the tree holds more than {} bytes of text",
                    caps.tree_text_bytes
                ),
            ));
        }
    }
    Ok(())
}

/// How a node is reached from its parent.
#[derive(Clone, Copy)]
enum Edge {
    /// The child at this position.
    Child(usize),
    /// A node-list property, which has no path of its own.
    Property,
}

/// The longest path a refusal text names; a longer one is cut.
const NAMED_PATH_BYTES: usize = 256;

/// The path of the node at table index `caps.nodes`, the first one past the
/// cap, as the walk would name it; `None` when the table is not a tree or
/// the walk would not produce that node. Runs before the wire rules and
/// the other caps, so it checks what it relies on and gives up otherwise:
/// every reference in range, after its node and made once, the node
/// reachable, no more levels than the depth cap, no key longer than the
/// raw key cap and no position the walk cuts. A node reached through a
/// property has no path of its own and is named by the node that holds
/// the property, the place an author can act on.
fn node_past_the_limit(wire: &WireTree, caps: &Caps) -> Option<String> {
    let mut parents: Vec<Option<(usize, Edge)>> = vec![None; wire.nodes.len()];
    for (index, node) in wire.nodes.iter().enumerate() {
        let children = node
            .children
            .iter()
            .enumerate()
            .map(|(position, &reference)| (reference, Edge::Child(position)));
        let in_props = node.props.iter().flat_map(|prop| match &prop.value {
            Value::Nodes(nodes) => nodes.as_slice(),
            _ => &[],
        });
        for (reference, edge) in
            children.chain(in_props.map(|&reference| (reference, Edge::Property)))
        {
            let slot = parents.get_mut(reference as usize)?;
            if slot.is_some() || reference as usize <= index {
                return None;
            }
            *slot = Some((index, edge));
        }
    }

    // Every step goes to a lower index, so the climb ends at the root. An
    // edge through a property drops what was climbed below it: the holder
    // is the node to name.
    let mut climb = Vec::new();
    let mut at = caps.nodes;
    while at != 0 {
        let (parent, edge) = parents[at]?;
        match edge {
            Edge::Child(position) if position >= caps.container_children => return None,
            Edge::Child(position) => climb.push((at, position)),
            Edge::Property => climb.clear(),
        }
        if climb.len() >= caps.depth {
            return None;
        }
        at = parent;
    }
    let key_of = |index: usize| -> Option<Option<String>> {
        match wire.nodes[index].key.as_deref() {
            Some(key) if key.len() > caps.raw_key_bytes => None,
            key => Some(key.map(clean_text)),
        }
    };
    let mut path = node_path(None, key_of(0)?.as_deref(), 0);
    for (index, position) in climb.into_iter().rev() {
        path = node_path(Some(&path), key_of(index)?.as_deref(), position);
    }
    if path.len() > NAMED_PATH_BYTES {
        let mut end = NAMED_PATH_BYTES;
        while !path.is_char_boundary(end) {
            end -= 1;
        }
        path.truncate(end);
        path.push('\u{2026}');
    }
    Some(path)
}

// =========================================================
// Pass 2: the wire rules
// =========================================================

/// Every index a node refers to: its children and the node lists in its
/// properties.
fn references(node: &WireNode) -> impl Iterator<Item = u32> + '_ {
    let in_props = node.props.iter().flat_map(|prop| match &prop.value {
        Value::Nodes(nodes) => nodes.as_slice(),
        _ => &[],
    });
    node.children.iter().chain(in_props).copied()
}

/// With each index referenced at most once and only from a lower index,
/// the table is a forest by construction and no tree can expand beyond
/// the node count. An unreferenced node other than the root is an orphan.
fn check_wire_rules(wire: &WireTree) -> Result<(), Refusal> {
    let mut referenced = vec![false; wire.nodes.len()];
    for (index, node) in wire.nodes.iter().enumerate() {
        for reference in references(node) {
            let Some(seen) = referenced.get_mut(reference as usize) else {
                return Err(refuse(
                    RefusalKind::IndexOutOfRange,
                    format!(
                        "node {index} refers to node {reference}, the table has {} nodes",
                        wire.nodes.len()
                    ),
                ));
            };
            if *seen {
                return Err(refuse(
                    RefusalKind::SharedReference,
                    format!("node {reference} is referred to more than once"),
                ));
            }
            if reference as usize <= index {
                return Err(refuse(
                    RefusalKind::BackwardReference,
                    format!("node {index} refers to node {reference}, which is not after it"),
                ));
            }
            *seen = true;
        }
    }
    if let Some(orphan) = referenced.iter().skip(1).position(|seen| !seen) {
        return Err(refuse(
            RefusalKind::Orphan,
            format!("node {} is not referred to by any node", orphan + 1),
        ));
    }
    Ok(())
}

// =========================================================
// Pass 3: the walk
// =========================================================

/// The properties of one node that the vocabulary knows, by name.
struct Props<'a> {
    values: HashMap<&'static str, &'a Value>,
}

impl<'a> Props<'a> {
    fn text(&self, name: &str) -> Option<&'a str> {
        match self.values.get(name) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    fn int(&self, name: &str) -> Option<i64> {
        match self.values.get(name) {
            Some(Value::Int(int)) => Some(*int),
            _ => None,
        }
    }

    fn text_owned(&self, name: &str) -> Option<String> {
        self.text(name).map(str::to_owned)
    }

    /// The properties as the struct their kind declares. They have passed
    /// `collect`, so only a property the kind requires and the node lacks
    /// can fail the read, and `decode` has reported that before.
    fn read<T: serde::de::DeserializeOwned>(&self) -> Result<T, String> {
        from_props(self.values.iter().map(|(name, value)| (*name, *value)))
            .map_err(|error| error.to_string())
    }

    /// Whether the node asks through `requires-ui` for a vocabulary level
    /// above the one this host draws, which makes it unusable.
    fn needs_newer_level(&self) -> bool {
        self.int("requires-ui")
            .is_some_and(|level| level > i64::from(HOST_LEVEL))
    }
}

fn newer_level_detail(kind: &str) -> String {
    format!("{kind} needs a newer vocabulary level than {HOST_LEVEL}")
}

/// `at` is the path of the place whose content nests too deep: the parent
/// of the node past the cap.
fn too_deep(at: &str, depth: usize, caps: &Caps) -> Refusal {
    refuse(
        RefusalKind::TooDeep,
        format!(
            "{at}: the content nests to depth {depth}, counting each fallback as a level, \
             the limit is {}",
            caps.depth
        ),
    )
}

/// Why a node cannot be drawn. The walk then looks for a fallback.
enum Unusable {
    Unknown,
    Level,
    /// A required property is absent. Carries the diagnostic's text, which
    /// names the property.
    Missing(String),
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

/// The most image sources one tree names. Each one past it keeps its
/// place and shows the host's placeholder.
const MAX_IMAGES: usize = 256;

/// Kinds that only a view's placement pass decodes. Anywhere the walk
/// meets one, it stands where the placement rules do not allow it.
pub(crate) const VIEW_PLACED_KINDS: &[&str] = &[
    "ts.inline",
    "ts.collection",
    "ts.item",
    "ts.results",
    "ts.split",
    "ts.detail",
];

struct Walker<'a> {
    wire: &'a WireTree,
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

/// The properties of a node as the struct its kind declares, or the
/// refusal for a list that does not read.
fn reading<T: serde::de::DeserializeOwned>(
    props: &Props<'_>,
    kind: &str,
    path: &str,
) -> Result<T, Refusal> {
    props.read().map_err(|reason| {
        refuse(
            RefusalKind::RequiredNodeUnusable,
            format!("{path}: the properties of {kind} do not read: {reason}"),
        )
    })
}

fn cut_block(text: &str, limit: usize) -> Option<String> {
    let total = text.chars().count();
    if total <= limit {
        return None;
    }
    let mut cut: String = text.chars().take(limit).collect();
    cut.push_str(&format!("… {} more characters", total - limit));
    Some(cut)
}

fn flag_of(node: &WireNode, name: &str) -> bool {
    node.props
        .iter()
        .any(|prop| prop.name == name && prop.value == Value::Flag(true))
}

fn fallback_of(node: &WireNode) -> Option<u32> {
    node.props
        .iter()
        .find_map(|prop| match (&*prop.name, &prop.value) {
            ("fallback", Value::Nodes(nodes)) if nodes.len() == 1 => Some(nodes[0]),
            _ => None,
        })
}

impl<'a> Walker<'a> {
    /// Keep the first refusal found below a container, where the walk
    /// cannot return it directly.
    fn park(&mut self, refusal: Refusal) {
        self.refused.get_or_insert(refusal);
    }

    /// The properties of a node as the struct its kind declares. A list
    /// that does not read is a gap in `decode`'s checks, so it refuses the
    /// tree at the node and does not panic.
    fn typed<T: serde::de::DeserializeOwned>(
        &mut self,
        props: &Props<'a>,
        kind: &str,
        path: &str,
    ) -> Option<T> {
        match reading(props, kind, path) {
            Ok(typed) => Some(typed),
            Err(refusal) => {
                self.park(refusal);
                None
            }
        }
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

    /// The properties the vocabulary knows. Unknown names, repeated
    /// names, values of the wrong type and names outside a closed set
    /// are reported and left out.
    fn collect(&mut self, def: &KindDef, node: &'a WireNode, path: &str) -> Props<'a> {
        let mut values: HashMap<&'static str, &'a Value> = HashMap::new();
        for Prop { name, value } in &node.props {
            if self.mode == Mode::InlineContent && name.starts_with("action.") {
                self.park(refuse(
                    RefusalKind::ActionInContent,
                    format!(
                        "{path}: content nodes hold no actions, {name:?} belongs on the inline"
                    ),
                ));
                continue;
            }
            let Some(prop) = def.prop(name) else {
                self.diagnostics.push(
                    DiagnosticKind::UnknownProperty,
                    path,
                    format!("{} has no property {name:?}", def.kind),
                );
                continue;
            };
            if PropType::of(value) != Some(prop.ty) {
                self.diagnostics.push(
                    DiagnosticKind::WrongPropertyType,
                    path,
                    format!("{name:?} must be {}", prop.ty.name()),
                );
                continue;
            }
            if let Value::Text(text) = value
                && !prop.values.is_empty()
                && !prop.values.contains(&text.as_str())
            {
                self.diagnostics.push(
                    DiagnosticKind::BadPropertyValue,
                    path,
                    format!("{name:?} has no value {text:?}"),
                );
                continue;
            }
            if values.contains_key(prop.name) {
                self.diagnostics.push(
                    DiagnosticKind::DuplicateProperty,
                    path,
                    format!("{name:?} is given twice, the first stays"),
                );
                continue;
            }
            values.insert(prop.name, value);
        }
        Props { values }
    }

    /// Decode node `index`. `siblings` holds the keys already taken in
    /// the container; `parent` is `None` for the root.
    fn node(
        &mut self,
        index: u32,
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
        let wire_node = &self.wire.nodes[index as usize];
        if self.mode == Mode::ViewContent && VIEW_PLACED_KINDS.contains(&wire_node.kind.as_str()) {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!(
                    "{} cannot stand here: a view's inline and collection stand in vertical \
                     stacks only, items inside the collection, a split in the vertical \
                     stacks from the root and a detail as its second pane",
                    wire_node.kind
                ),
            ));
        }
        if self.mode == Mode::Content && vocabulary::LATER_KINDS.contains(&wire_node.kind.as_str())
        {
            return Err(refuse(
                RefusalKind::LaterStep,
                format!(
                    "{} arrives with a later step and cannot be used in an inline view yet",
                    wire_node.kind
                ),
            ));
        }
        if self.mode == Mode::CellContent && !CELL_KINDS.contains(&wire_node.kind.as_str()) {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!(
                    "a grid's cell holds texts, icons, badges and times in stacks, not {:?}",
                    wire_node.kind
                ),
            ));
        }
        if self.mode == Mode::InlineContent {
            let kind = wire_node.kind.as_str();
            if vocabulary::LATER_KINDS.contains(&kind) {
                return Err(refuse(
                    RefusalKind::LaterStep,
                    format!(
                        "{kind} arrives with a later step and cannot be used in an inline view yet"
                    ),
                ));
            }
            if vocabulary::NOT_INLINE_KINDS.contains(&kind) {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{kind} cannot be placed inside an inline view"),
                ));
            }
        }

        let Some((key, path)) = self.key_and_path(wire_node, parent, position, siblings) else {
            return Ok(None);
        };

        let why = match self.decode(wire_node, &path, depth) {
            Ok(Some(kind)) => {
                return Ok(Some(ValidNode {
                    key,
                    path,
                    key_path: String::new(),
                    state_taken: false,
                    kind,
                }));
            }
            Ok(None) => return Ok(None),
            Err(why) => why,
        };
        // `decode` has reported a missing property itself.
        let (reported, cause) = match why {
            Unusable::Unknown => (
                Some(DiagnosticKind::UnknownKind),
                format!("the kind {:?} is not known", wire_node.kind),
            ),
            Unusable::Level => (
                Some(DiagnosticKind::UnusableKind),
                newer_level_detail(&wire_node.kind),
            ),
            Unusable::Missing(detail) => (None, detail),
        };
        if let Some(kind) = reported {
            self.diagnostics.push(kind, &path, cause.clone());
        }
        if let Some(fallback) = fallback_of(wire_node) {
            // The fallback stands where the node stood. Its own key is
            // checked among the same siblings, so the unusable node's
            // key is free again.
            if let Some(key) = &key {
                siblings.remove(key);
            }
            // Each hop counts as a level: a chain of fallbacks through the
            // whole table recurses once per hop, and the depth cap is what
            // bounds the recursion.
            return self.node(fallback, parent, position, depth + 1, siblings);
        }
        if flag_of(wire_node, "required") {
            return Err(refuse(
                RefusalKind::RequiredNodeUnusable,
                format!("{path}: a required node is unusable: {cause}"),
            ));
        }
        Ok(None)
    }

    /// The cleaned key of a node and its path. `None` when the key is
    /// unusable or taken by an earlier sibling: the node is dropped, and
    /// the diagnostic is reported.
    fn key_and_path(
        &mut self,
        wire_node: &WireNode,
        parent: Option<&str>,
        position: usize,
        siblings: &mut HashSet<String>,
    ) -> Option<(Option<String>, String)> {
        // A diagnostic needs the path before the key is known to be
        // good, so the path uses the cleaned key when it has one.
        let cleaned_key = wire_node.key.as_deref().map(clean_text);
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

    /// The content of a node. `Err` says why it cannot be used;
    /// `Ok(None)` means a repair dropped it and has been reported.
    fn decode(
        &mut self,
        node: &'a WireNode,
        path: &str,
        depth: usize,
    ) -> Result<Option<ValidKind<Icon>>, Unusable> {
        let Some(def) = vocabulary::find(&node.kind) else {
            return Err(Unusable::Unknown);
        };
        let view_display =
            self.mode == Mode::ViewContent && matches!(def.kind, "ts.empty" | "ts.status");
        if vocabulary::PLACEMENT_KINDS.contains(&def.kind) && !view_display {
            return Err(Unusable::Unknown);
        }
        let props = self.collect(def, node, path);
        if props.needs_newer_level() {
            return Err(Unusable::Level);
        }
        for prop in def.props {
            if prop.required && !props.values.contains_key(prop.name) {
                let detail = format!("{} needs the property {:?}", def.kind, prop.name);
                self.diagnostics
                    .push(DiagnosticKind::MissingProperty, path, detail.clone());
                return Err(Unusable::Missing(detail));
            }
        }
        Ok(self.decode_kind(def.kind, node, &props, path, depth))
    }

    fn decode_kind(
        &mut self,
        kind: &str,
        node: &'a WireNode,
        props: &Props<'a>,
        path: &str,
        depth: usize,
    ) -> Option<ValidKind<Icon>> {
        // Required properties are present when this runs, so the
        // `expect`s below name a guarantee of `decode`.
        Some(match kind {
            "ts.stack" => {
                let stack: StackProps = self.typed(props, kind, path)?;
                ValidKind::Stack {
                    axis: stack.axis.unwrap_or_default(),
                    gap: stack.gap.unwrap_or_default(),
                    align: stack.align.unwrap_or_default(),
                    children: self.children(node, path, depth),
                }
            }
            "ts.group" => {
                let group: GroupProps = self.typed(props, kind, path)?;
                let title = self.line(&group.title, path);
                if is_blank(&title) {
                    self.park(refuse(
                        RefusalKind::MissingLabel,
                        format!("{path}: a group needs a title a screen reader can name it by"),
                    ));
                    return None;
                }
                let children = self.children(node, path, depth);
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
            "ts.divider" => ValidKind::Divider,
            "ts.spacer" => ValidKind::Spacer,
            "ts.text" => {
                let text: TextProps = self.typed(props, kind, path)?;
                self.text(&text, path)
            }
            "ts.icon" => {
                let icon: IconProps = self.typed(props, kind, path)?;
                ValidKind::Icon {
                    icon: Icon::from_wire(&icon.icon_kind, &icon.icon),
                    size: icon.size.unwrap_or_default(),
                    tone: icon.tone.unwrap_or_default(),
                    label: self.icon_label(icon.label.as_deref(), path),
                }
            }
            "ts.badge" => {
                let badge: BadgeProps = self.typed(props, kind, path)?;
                ValidKind::Badge {
                    label: self.line(&badge.label, path),
                    tone: badge.tone.unwrap_or_default(),
                }
            }
            "ts.facts" => {
                let facts: FactsProps = self.typed(props, kind, path)?;
                ValidKind::Facts {
                    facts: self.facts(&facts, path),
                }
            }
            "ts.progress" => {
                let progress: ProgressProps = self.typed(props, kind, path)?;
                ValidKind::Progress {
                    label: self.line(&progress.label, path),
                    fraction: progress
                        .fraction
                        .map(|fraction| self.fraction(fraction, path)),
                }
            }
            "ts.time" => {
                let time: TimeProps = self.typed(props, kind, path)?;
                let unix_seconds = time.unix_seconds;
                if !(0..=MAX_UNIX_SECONDS).contains(&unix_seconds) {
                    self.diagnostics.push(
                        DiagnosticKind::TimeOutOfRange,
                        path,
                        format!("{unix_seconds} seconds is outside 0 to {MAX_UNIX_SECONDS}, the node is dropped"),
                    );
                    return None;
                }
                ValidKind::Time {
                    unix_seconds,
                    style: time.style.unwrap_or_default(),
                }
            }
            "ts.empty" => {
                if props.text("action.primary.command").is_some() {
                    self.diagnostics.push(
                        DiagnosticKind::MisplacedKind,
                        path,
                        "an empty state outside a list has no action, the action is ignored",
                    );
                }
                let empty: EmptyProps = self.typed(props, kind, path)?;
                ValidKind::Empty {
                    title: self.line(&empty.title, path),
                    description: empty
                        .description
                        .as_deref()
                        .map(|text| self.line(text, path)),
                    icon: self.icon(empty.icon_kind.as_deref(), empty.icon.as_deref(), path),
                }
            }
            "ts.status" => {
                if self.status.is_some() {
                    self.park(refuse(
                        RefusalKind::MisplacedKind,
                        format!("{path}: a view has at most one status line"),
                    ));
                    return None;
                }
                let status: StatusProps = self.typed(props, kind, path)?;
                let text = self.line(&status.text, path);
                self.status = Some(text.clone());
                ValidKind::Status { text }
            }
            "ts.scroll" => {
                if node.key.is_none() {
                    self.park(refuse(
                        RefusalKind::MissingKey,
                        format!("{path}: a scroll needs a key, so the host can keep its position"),
                    ));
                    return None;
                }
                let [child] = node.children[..] else {
                    self.park(refuse(
                        RefusalKind::MisplacedKind,
                        format!(
                            "{path}: a scroll holds exactly one child, this one has {}",
                            node.children.len()
                        ),
                    ));
                    return None;
                };
                match self.node(child, Some(path), 0, depth + 1, &mut HashSet::new()) {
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
            "ts.code" => {
                let code: CodeProps = self.typed(props, kind, path)?;
                ValidKind::Code {
                    text: self.block(&code.text, path),
                    wrap: code.wrap,
                }
            }
            "ts.markdown" => {
                let markdown: MarkdownProps = self.typed(props, kind, path)?;
                ValidKind::Markdown {
                    source: self.block(&markdown.source, path),
                }
            }
            "ts.image" => {
                let image: ImageProps = self.typed(props, kind, path)?;
                self.image(&image, path)?
            }
            other => unreachable!("the vocabulary lists {other:?} without a decoder"),
        })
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

    /// An image. Its alt text is structural, so an image without one
    /// refuses the tree. Past [`MAX_IMAGES`] sources in one tree an image
    /// keeps its place and draws the host's placeholder.
    fn image(&mut self, image: &ImageProps, path: &str) -> Option<ValidKind<Icon>> {
        let decorative = image.decorative;
        let alt = image.alt.as_deref().map(|alt| self.line(alt, path));
        let alt = match (alt, decorative) {
            (_, true) => None,
            (Some(alt), false) if !is_blank(&alt) => Some(alt),
            _ => {
                self.park(refuse(
                    RefusalKind::MissingAlt,
                    format!("{path}: an image needs an alt text or the decorative flag"),
                ));
                return None;
            }
        };
        let fit = image.fit;
        let raw = image.source.as_str();
        let source = match image.source_kind.as_str() {
            "asset" => Some(clean_text(raw))
                .filter(|path| !is_blank(path))
                .map(ImageSource::Asset),
            _ => usable_key(raw, self.caps).map(ImageSource::Key),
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

    fn children(&mut self, node: &'a WireNode, path: &str, depth: usize) -> Vec<ValidNode<Icon>> {
        let limit = self.caps.container_children;
        let mut siblings = HashSet::new();
        let mut children = Vec::new();
        for (position, &index) in node.children.iter().enumerate().take(limit) {
            match self.node(index, Some(path), position, depth + 1, &mut siblings) {
                Ok(Some(child)) => children.push(child),
                Ok(None) => {}
                Err(refusal) => {
                    self.refused = Some(refusal);
                    return Vec::new();
                }
            }
        }
        if node.children.len() > limit {
            let more = node.children.len() - limit;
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

    fn text(&mut self, text: &TextProps, path: &str) -> ValidKind<Icon> {
        let content = self.block(&text.text, path);

        let length = content.encode_utf16().count();
        let offsets = text.highlights.as_slice();
        let highlights: Vec<u32> = offsets
            .iter()
            .filter_map(|&offset| u32::try_from(offset).ok())
            .filter(|&offset| (offset as usize) < length)
            .collect();
        if highlights.len() != offsets.len() {
            self.diagnostics.push(
                DiagnosticKind::HighlightsDropped,
                path,
                "highlight offsets outside the text are dropped",
            );
        }

        let max_lines = match text.max_lines {
            Some(lines) if lines >= 1 => Some(u32::try_from(lines).unwrap_or(u32::MAX)),
            Some(lines) => {
                self.diagnostics.push(
                    DiagnosticKind::BadPropertyValue,
                    path,
                    format!("max-lines is {lines}, it must be at least 1"),
                );
                None
            }
            None => None,
        };

        ValidKind::Text {
            content,
            style: text.style.unwrap_or_default(),
            tone: text.tone.unwrap_or_default(),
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

    fn facts(&mut self, props: &FactsProps, path: &str) -> Vec<(String, FactValue)> {
        let labels = props.labels.as_slice();
        let values = props.values.as_slice();
        let kinds = props.kinds.as_slice();
        if labels.len() != values.len() {
            self.diagnostics.push(
                DiagnosticKind::FactsMismatch,
                path,
                format!(
                    "{} labels and {} values, the shorter list decides",
                    labels.len(),
                    values.len()
                ),
            );
        }
        let given = labels.len().min(values.len());
        if given > self.caps.facts {
            self.diagnostics.push(
                DiagnosticKind::FactsCut,
                path,
                format!("{given} facts, the first {} are kept", self.caps.facts),
            );
        }
        let mut facts = Vec::new();
        for (position, (label, value)) in
            labels.iter().zip(values).take(self.caps.facts).enumerate()
        {
            let kind = kinds.get(position).map_or("text", String::as_str);
            let label = self.line(label, path);
            let value = match kind {
                "text" => FactValue::Text(self.line(value, path)),
                other => {
                    let Some(style) = TimeStyle::from_wire_name(other) else {
                        self.diagnostics.push(
                            DiagnosticKind::BadPropertyValue,
                            path,
                            format!("the fact kind {other:?} is not known, the fact is dropped"),
                        );
                        continue;
                    };
                    let Ok(unix_seconds) = value.parse::<i64>() else {
                        self.diagnostics.push(
                            DiagnosticKind::BadPropertyValue,
                            path,
                            "a time fact does not hold a whole number of seconds, the fact is dropped",
                        );
                        continue;
                    };
                    if !(0..=MAX_UNIX_SECONDS).contains(&unix_seconds) {
                        self.diagnostics.push(
                            DiagnosticKind::TimeOutOfRange,
                            path,
                            format!("{unix_seconds} seconds is outside 0 to {MAX_UNIX_SECONDS}, the fact is dropped"),
                        );
                        continue;
                    }
                    FactValue::Time {
                        unix_seconds,
                        style,
                    }
                }
            };
            facts.push((label, value));
        }
        facts
    }
}

/// The path of a node: its parent's path and a segment, the cleaned key
/// when it has one and `#` and the position otherwise. The root stands as
/// `/` unless it has a key.
fn node_path(parent: Option<&str>, cleaned_key: Option<&str>, position: usize) -> String {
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
fn usable_key(raw: &str, caps: &Caps) -> Option<String> {
    let cleaned = clean_text(raw);
    (!cleaned.is_empty() && !is_blank(&cleaned) && cleaned.len() <= caps.key_bytes)
        .then_some(cleaned)
}

fn walker<'a>(wire: &'a WireTree, caps: &'a Caps, mode: Mode) -> Walker<'a> {
    Walker {
        wire,
        caps,
        mode,
        diagnostics: Diagnostics::default(),
        refused: None,
        status: None,
        images: 0,
    }
}

/// Check and decode a content tree: the nodes of the display
/// vocabulary below a root of any of its kinds.
pub fn validate_content(wire: &WireTree, caps: &Caps) -> Result<Checked<ValidNode<Icon>>, Refusal> {
    check_counts(wire, caps)?;
    check_wire_rules(wire)?;

    let mut walker = walker(wire, caps, Mode::Content);
    let root = walker.node(0, None, 0, 1, &mut HashSet::new());
    if let Some(refusal) = walker.refused.take() {
        return Err(refusal);
    }
    match root? {
        Some(mut root) => {
            KeyPaths::default().assign(&mut root, &mut walker.diagnostics);
            Ok(walker.diagnostics.finish(root))
        }
        None => Err(refuse(
            RefusalKind::RootUnusable,
            "the root node cannot be used",
        )),
    }
}

/// Check and decode the tree a `stats` item of a settings page is
/// answered with: a single `ts.facts` node at the root, whose facts are
/// the rows.
pub fn validate_stats(
    wire: &WireTree,
    caps: &Caps,
) -> Result<Checked<Vec<(String, FactValue)>>, Refusal> {
    check_counts(wire, caps)?;
    check_wire_rules(wire)?;

    let root = &wire.nodes[0];
    if root.kind != "ts.facts" {
        return Err(refuse(
            RefusalKind::WrongRoot,
            format!(
                "a stats tree is a ts.facts node, this root is {:?}",
                root.kind
            ),
        ));
    }
    let mut walker = walker(wire, caps, Mode::Content);
    let root = walker.node(0, None, 0, 1, &mut HashSet::new());
    if let Some(refusal) = walker.refused.take() {
        return Err(refusal);
    }
    match root?.map(|root| root.kind) {
        Some(ValidKind::Facts { facts }) => Ok(walker.diagnostics.finish(facts)),
        _ => Err(refuse(
            RefusalKind::RootUnusable,
            "the facts node cannot be used",
        )),
    }
}

impl<'a> Walker<'a> {
    /// The actions a `ts.inline` or `ts.item` node carries. `None` when
    /// a command is over the payload cap: the caller decides whether
    /// that refuses the tree or drops the row.
    ///
    /// `destructive` reads each slot's destructive flag, which a view's
    /// stops and a search response's rows keep; a search's inline view
    /// passes `false`, and `ignore_view_only` reports its flags.
    fn actions(
        &mut self,
        props: &Props<'a>,
        path: &str,
        destructive: bool,
    ) -> Option<Actions<String>> {
        let mut actions = Actions::new();
        for slot in [
            Slot::Primary,
            Slot::Secondary,
            Slot::Copy,
            Slot::Reveal,
            Slot::Delete,
            Slot::OpenSettings,
        ] {
            let name = slot.wire_name();
            let label = props.text_owned(&format!("action.{name}.label"));
            let Some(command) = props.text_owned(&format!("action.{name}.command")) else {
                if label.is_some() {
                    self.diagnostics.push(
                        DiagnosticKind::MissingProperty,
                        path,
                        format!("the {name} action has a label and no command, it is ignored"),
                    );
                }
                continue;
            };
            if command.len() > self.caps.action_payload {
                return None;
            }
            let label = label
                .map(|label| self.line(&label, path))
                .filter(|label| !is_blank(label));
            let mut action = match label {
                Some(label) => Action::labeled(label, command),
                None => Action::new(command),
            };
            action.destructive = destructive
                && props
                    .values
                    .get(format!("action.{name}.destructive").as_str())
                    == Some(&&Value::Flag(true));
            match slot {
                Slot::Primary => actions.primary = Some(action),
                Slot::Secondary => actions.secondary = Some(action),
                Slot::Copy => actions.copy = Some(action),
                Slot::Reveal => actions.reveal = Some(action),
                Slot::Delete => actions.delete = Some(action),
                Slot::OpenSettings => actions.open_settings = Some(action),
                // `Slot` is `non_exhaustive` for authors; a slot added
                // later has no place in `Actions` until it gets one here.
                _ => {}
            }
        }
        Some(actions)
    }

    /// Report what only a view's list draws when it reaches a search
    /// response: an item's accessories and cell. A result row keeps a
    /// slot's destructive flag, as the launcher can ask before it runs
    /// the action; a search's inline view does not, so there the flag
    /// counts as view-only too and the action runs as it would without it.
    fn ignore_view_only(&mut self, props: &Props<'a>, path: &str, keeps_destructive: bool) {
        let drawn_in_view_only = props
            .values
            .iter()
            .any(|(name, _)| *name == "accessories" || *name == "cell");
        let dropped_flag = !keeps_destructive
            && props.values.iter().any(|(name, value)| {
                name.ends_with(".destructive") && **value == Value::Flag(true)
            });
        if dropped_flag {
            self.diagnostics.push(
                DiagnosticKind::ViewOnly,
                path,
                "accessories, cells and destructive flags take effect only in a view, they are ignored here",
            );
        } else if drawn_in_view_only {
            self.diagnostics.push(
                DiagnosticKind::ViewOnly,
                path,
                "accessories and cells take effect only in a view, they are ignored here",
            );
        }
    }

    fn offsets(&mut self, given: &[i64], name: &str, text: &str, path: &str) -> Vec<u32> {
        let length = text.encode_utf16().count();
        let kept: Vec<u32> = given
            .iter()
            .filter_map(|&offset| u32::try_from(offset).ok())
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
}

/// The `ts.inline` node an inline view is drawn from: the root, or the
/// fallback that stands in for a root of a newer vocabulary level.
struct InlineRoot<'a> {
    key: String,
    node: &'a WireNode,
    props: Props<'a>,
    /// The root stands above its content at depth 0; each fallback hop
    /// adds a level, as in the walk.
    depth: usize,
}

/// Where the root's diagnostics point: it has no place among the paths of
/// its content.
const INLINE_PATH: &str = "<inline>";

impl<'a> Walker<'a> {
    fn inline_root(&mut self, index: u32, depth: usize) -> Result<InlineRoot<'a>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(INLINE_PATH, depth, self.caps));
        }
        let node = &self.wire.nodes[index as usize];
        if node.kind != "ts.inline" {
            return Err(refuse(
                RefusalKind::WrongRoot,
                format!(
                    "the root of an inline view is ts.inline, not {:?}",
                    node.kind
                ),
            ));
        }
        let key = node
            .key
            .as_deref()
            .and_then(|key| usable_key(key, self.caps))
            .ok_or_else(|| {
                refuse(
                    RefusalKind::MissingKey,
                    "an inline view needs a key of 1 to 128 bytes",
                )
            })?;

        let def = vocabulary::find("ts.inline").expect("the vocabulary lists ts.inline");
        let props = self.collect(def, node, INLINE_PATH);
        if !props.needs_newer_level() {
            return Ok(InlineRoot {
                key,
                node,
                props,
                depth,
            });
        }
        self.diagnostics.push(
            DiagnosticKind::UnusableKind,
            INLINE_PATH,
            newer_level_detail(&node.kind),
        );
        // A root without a fallback leaves nothing to show, whether or not
        // it carries `required`.
        match fallback_of(node) {
            Some(fallback) => self.inline_root(fallback, depth + 1),
            None => Err(refuse(
                RefusalKind::RootUnusable,
                "the root ts.inline needs a newer vocabulary level and has no fallback",
            )),
        }
    }
}

/// Check and decode the tree of an inline view: a `ts.inline` root with
/// its title, score and actions as properties and one content node as
/// its child.
pub fn validate_inline(
    wire: &WireTree,
    caps: &Caps,
) -> Result<Checked<ValidInline<Icon>>, Refusal> {
    check_counts(wire, caps)?;
    check_wire_rules(wire)?;

    let mut walker = walker(wire, caps, Mode::Content);
    let InlineRoot {
        key,
        node: root,
        props,
        depth,
    } = walker.inline_root(0, 0)?;
    let path = INLINE_PATH;

    let inline: InlineProps = reading(&props, "ts.inline", path)?;
    let title = walker.line(&inline.title, path);
    if is_blank(&title) {
        return Err(refuse(
            RefusalKind::BlankTitle,
            "an inline view needs a title that shows something",
        ));
    }
    walker.ignore_view_only(&props, path, false);
    let score = inline
        .score
        .map_or(0, |score| score.clamp(0, MAX_INLINE_SCORE));
    let Some(actions) = walker.actions(&props, path, false) else {
        return Err(refuse(
            RefusalKind::ActionTooLarge,
            format!("an action command is over {} bytes", caps.action_payload),
        ));
    };

    let [content_index] = root.children[..] else {
        return Err(refuse(
            RefusalKind::InlineContent,
            format!(
                "an inline view has exactly one content node, this one has {}",
                root.children.len()
            ),
        ));
    };
    walker.mode = Mode::InlineContent;
    let content = walker.node(content_index, None, 0, depth + 1, &mut HashSet::new());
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
        score: u32::try_from(score).expect("clamped to 0..=1000"),
        actions,
        content,
    };
    Ok(walker.diagnostics.finish(value))
}

/// The highest inline score; larger values count as this one.
const MAX_INLINE_SCORE: i64 = 1_000;

/// Check and decode the tree of a search response's rows: a
/// `ts.results` root with one `ts.item` per row.
pub fn validate_results(
    wire: &WireTree,
    caps: &Caps,
) -> Result<Checked<ValidResults<Icon>>, Refusal> {
    check_counts(wire, caps)?;
    check_wire_rules(wire)?;

    let root = &wire.nodes[0];
    if root.kind != "ts.results" {
        return Err(refuse(
            RefusalKind::WrongRoot,
            format!(
                "the root of a results tree is ts.results, not {:?}",
                root.kind
            ),
        ));
    }

    let mut walker = walker(wire, caps, Mode::Content);
    let def = vocabulary::find("ts.item").expect("the vocabulary lists ts.item");
    let mut keys = HashSet::new();
    let mut items = Vec::new();
    for (position, &index) in root.children.iter().enumerate().take(caps.items) {
        let path = format!("/{position}");
        // The results root stands above its rows at depth 0.
        if let Some(item) = walker.item(def, index, &path, 1, &mut keys, None)? {
            items.push(item);
        }
    }
    if root.children.len() > caps.items {
        walker.diagnostics.push(
            DiagnosticKind::ChildrenCut,
            "/",
            format!(
                "{} rows over the limit of {} are cut",
                root.children.len() - caps.items,
                caps.items
            ),
        );
    }
    Ok(walker.diagnostics.finish(ValidResults { items }))
}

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

impl<'a> Walker<'a> {
    /// One row, or `None` with a diagnostic for a row that cannot be used,
    /// as user data can be bad in ways code cannot prevent: a results tree
    /// drops it, a collection keeps an inert slot in its place. A row of a
    /// newer vocabulary level follows the rule of a node in the walk: its
    /// fallback stands in, else a `required` row refuses the tree, else
    /// it is unusable. `list` is `None` for a search response's row.
    fn item(
        &mut self,
        def: &'static KindDef,
        index: u32,
        position_path: &str,
        depth: usize,
        keys: &mut HashSet<String>,
        list: Option<InList<'_>>,
    ) -> Result<Option<ValidItem<Icon>>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(position_path, depth, self.caps));
        }
        let node = &self.wire.nodes[index as usize];
        if node.kind != "ts.item" {
            self.diagnostics.push(
                DiagnosticKind::MisplacedKind,
                position_path,
                format!("a list holds ts.item nodes, {:?} is dropped", node.kind),
            );
            return Ok(None);
        }
        let Some(key) = node
            .key
            .as_deref()
            .and_then(|key| usable_key(key, self.caps))
        else {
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

        let props = self.collect(def, node, &path);
        if props.needs_newer_level() {
            self.diagnostics.push(
                DiagnosticKind::UnusableKind,
                &path,
                newer_level_detail(&node.kind),
            );
            if let Some(fallback) = fallback_of(node) {
                // The fallback stands where the row stood, so the unusable
                // row's key is free again for it.
                keys.remove(&key);
                return self.item(def, fallback, position_path, depth + 1, keys, list);
            }
            if flag_of(node, "required") {
                return Err(refuse(
                    RefusalKind::RequiredNodeUnusable,
                    format!(
                        "{path}: a required row is unusable: {}",
                        newer_level_detail(&node.kind)
                    ),
                ));
            }
            return Ok(None);
        }
        let row: ItemProps = reading(&props, "ts.item", &path)?;
        let mut title = self.line(&row.title, &path);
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
            self.ignore_view_only(&props, &path, true);
        }
        // A view's item and a search's row both keep a destructive flag.
        let Some(actions) = self.actions(&props, &path, true) else {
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

        let subtitle = row.subtitle.as_deref().map(|text| self.line(text, &path));
        let mut title_highlights =
            self.offsets(&row.title_highlights, "title-highlights", &title, &path);
        let mut subtitle_highlights = self.offsets(
            &row.subtitle_highlights,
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
        let keywords = row
            .keywords
            .iter()
            .map(|keyword| self.line(keyword, &path))
            .collect();
        let icon = self.icon(row.icon_kind.as_deref(), row.icon.as_deref(), &path);
        let accessories = match list {
            Some(_) => self.accessories(&props, &path),
            None => Vec::new(),
        };
        let cell = match (list, props.values.get("cell")) {
            (Some(InList { grid: true, .. }), Some(Value::Nodes(nodes))) => match nodes[..] {
                [] => None,
                [cell] => self.cell(cell, &path, depth + 1)?,
                _ => {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        format!("{path}: an item has one cell"),
                    ));
                }
            },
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
            score: u32::try_from(row.score.unwrap_or(0).max(0)).unwrap_or(u32::MAX),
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
        index: u32,
        item: &str,
        depth: usize,
    ) -> Result<Option<ValidNode<Icon>>, Refusal> {
        let path = format!("{item}/#cell");
        let mode = std::mem::replace(&mut self.mode, Mode::CellContent);
        let cell = self.node(index, Some(&path), 0, depth, &mut HashSet::new());
        self.mode = mode;
        if let Some(refusal) = self.refused.take() {
            return Err(refusal);
        }
        cell
    }

    /// An icon's spoken label, one line; a blank label leaves the icon
    /// decorative.
    fn icon_label(&mut self, label: Option<&str>, path: &str) -> Option<String> {
        let label = self.line(label?, path);
        (!is_blank(&label)).then_some(label)
    }

    /// The icon a node names through `icon-kind` and `icon`.
    fn icon(&mut self, kind: Option<&str>, value: Option<&str>, path: &str) -> Option<Icon> {
        match (kind, value) {
            (Some(kind), Some(value)) => Icon::from_wire(kind, value),
            (None, None) => None,
            _ => {
                self.diagnostics.push(
                    DiagnosticKind::MissingProperty,
                    path,
                    "icon-kind and icon belong together, the icon is dropped",
                );
                None
            }
        }
    }

    /// The accessories a view's row names: leaf nodes of four kinds, at
    /// most three. A leaf of another kind or an unusable one is dropped.
    fn accessories(&mut self, props: &Props<'a>, path: &str) -> Vec<ValidAccessory<Icon>> {
        let Some(Value::Nodes(indices)) = props.values.get("accessories") else {
            return Vec::new();
        };
        let mut accessories = Vec::new();
        let mut over = 0;
        for &index in indices.iter() {
            let node = &self.wire.nodes[index as usize];
            let Some(def) = vocabulary::find(&node.kind)
                .filter(|def| matches!(def.kind, "ts.text" | "ts.time" | "ts.badge" | "ts.icon"))
            else {
                self.diagnostics.push(
                    DiagnosticKind::MisplacedKind,
                    path,
                    format!(
                        "an accessory is text, a time, a badge or an icon, {:?} is dropped",
                        node.kind
                    ),
                );
                continue;
            };
            let leaf = self.collect(def, node, path);
            if leaf.needs_newer_level() {
                self.diagnostics.push(
                    DiagnosticKind::UnusableKind,
                    path,
                    newer_level_detail(&node.kind),
                );
                continue;
            }
            // A leaf that lacks its required property does not read, which
            // is the same as a leaf without its value: it is dropped below.
            let accessory = match def.kind {
                "ts.text" => leaf
                    .read::<TextProps>()
                    .ok()
                    .map(|text| ValidAccessory::Text(self.line(&text.text, path))),
                "ts.time" => leaf
                    .read::<TimeProps>()
                    .ok()
                    .map(|time| time.unix_seconds)
                    .filter(|seconds| (0..=MAX_UNIX_SECONDS).contains(seconds))
                    .map(|unix_seconds| ValidAccessory::Time { unix_seconds }),
                "ts.badge" => leaf
                    .read::<BadgeProps>()
                    .ok()
                    .map(|badge| ValidAccessory::Badge {
                        label: self.line(&badge.label, path),
                        tone: badge.tone.unwrap_or_default(),
                    }),
                _ => Some(ValidAccessory::Icon {
                    icon: self.icon(leaf.text("icon-kind"), leaf.text("icon"), path),
                    label: self.icon_label(leaf.text("label"), path),
                }),
            };
            let Some(accessory) = accessory else {
                self.diagnostics.push(
                    DiagnosticKind::MissingProperty,
                    path,
                    format!("an accessory {} lacks its value, it is dropped", def.kind),
                );
                continue;
            };
            if accessories.len() == MAX_ACCESSORIES {
                over += 1;
                continue;
            }
            accessories.push(accessory);
        }
        if over > 0 {
            self.diagnostics.push(
                DiagnosticKind::ChildrenCut,
                path,
                format!("a row shows {MAX_ACCESSORIES} accessories, {over} more are dropped"),
            );
        }
        accessories
    }
}

// =========================================================
// Views: the placement pass
// =========================================================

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

/// Whether a stack lays its children out one below the other, by its raw
/// `axis` property, whose default is vertical.
fn is_vertical_stack(node: &WireNode) -> bool {
    node.kind == "ts.stack"
        && node
            .props
            .iter()
            .find(|prop| prop.name == "axis")
            .is_none_or(|prop| prop.value == Value::Text("vertical".into()))
}

/// Whether a node asks for a newer vocabulary level, read from the raw
/// properties without reporting anything about them.
fn asks_newer_level(node: &WireNode) -> bool {
    node.props.iter().any(|prop| {
        prop.name == "requires-ui"
            && matches!(prop.value, Value::Int(level) if level > i64::from(HOST_LEVEL))
    })
}

/// Whether the inline or the collection stands anywhere below `index`.
fn holds_placement(wire: &WireTree, index: u32) -> bool {
    let node = &wire.nodes[index as usize];
    matches!(
        node.kind.as_str(),
        "ts.inline" | "ts.collection" | "ts.split"
    ) || node
        .children
        .iter()
        .any(|&child| holds_placement(wire, child))
}

/// A placement node of a newer vocabulary level: its fallback stands in,
/// else a `required` node refuses the tree, else it is dropped (and a
/// dropped root refuses the tree, as nothing is left to show).
enum Unplaced {
    Fallback(u32),
    Dropped,
}

impl<'a> Walker<'a> {
    /// Place node `index` of a view. Vertical stacks that hold the inline
    /// or the collection are taken apart, so their children are placed in
    /// order; every other node is a display node and goes through the walk.
    fn place(
        &mut self,
        index: u32,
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
        let wire_node = &self.wire.nodes[index as usize];
        // A stack of a newer level is not taken apart: the walk below
        // gives it its fallback, as for any display node.
        let usable_stack = is_vertical_stack(wire_node) && !asks_newer_level(wire_node);
        let placed = match wire_node.kind.as_str() {
            "ts.inline" => self.place_inline(index, parent, position, depth, siblings, view)?,
            "ts.collection" => {
                self.place_collection(index, parent, position, depth, siblings, view)?
            }
            "ts.split" => self.place_split(index, parent, position, depth, siblings, view)?,
            _ if usable_stack && holds_placement(self.wire, index) => {
                let Some((_, path)) = self.key_and_path(wire_node, parent, position, siblings)
                else {
                    return self.dropped_root(parent);
                };
                let limit = self.caps.container_children;
                let mut inner = HashSet::new();
                for (position, &child) in wire_node.children.iter().enumerate().take(limit) {
                    self.place(child, Some(&path), position, depth + 1, &mut inner, view)?;
                }
                if wire_node.children.len() > limit {
                    self.diagnostics.push(
                        DiagnosticKind::ChildrenCut,
                        &path,
                        format!(
                            "{} children over the limit of {limit} are cut",
                            wire_node.children.len() - limit
                        ),
                    );
                }
                return Ok(());
            }
            _ => {
                let node = self.node(index, parent, position, depth, siblings)?;
                if let Some(refusal) = self.refused.take() {
                    return Err(refusal);
                }
                return match node {
                    Some(node) => {
                        view.display(node);
                        Ok(())
                    }
                    None => self.dropped_root(parent),
                };
            }
        };
        match placed {
            None => Ok(()),
            Some(Unplaced::Fallback(fallback)) => {
                self.place(fallback, parent, position, depth + 1, siblings, view)
            }
            Some(Unplaced::Dropped) => self.dropped_root(parent),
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

    /// The rule for a placement node of a newer level, after its
    /// diagnostic.
    fn unplaced(&mut self, node: &WireNode, path: &str) -> Result<Unplaced, Refusal> {
        self.diagnostics.push(
            DiagnosticKind::UnusableKind,
            path,
            newer_level_detail(&node.kind),
        );
        if let Some(fallback) = fallback_of(node) {
            return Ok(Unplaced::Fallback(fallback));
        }
        if flag_of(node, "required") {
            return Err(refuse(
                RefusalKind::RequiredNodeUnusable,
                format!(
                    "{path}: a required node is unusable: {}",
                    newer_level_detail(&node.kind)
                ),
            ));
        }
        Ok(Unplaced::Dropped)
    }

    /// The view's split: at the root or in the vertical stacks below it,
    /// the last thing of the view. What stands before it (display nodes
    /// and the inline) takes its natural height across the whole width;
    /// the first pane is placed as a root without a split is, the second
    /// is a detail beside the collection or display content.
    fn place_split(
        &mut self,
        index: u32,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<Option<Unplaced>, Refusal> {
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
        let node = &self.wire.nodes[index as usize];
        let Some((_, path)) = self.key_and_path(node, parent, position, siblings) else {
            return Ok(Some(Unplaced::Dropped));
        };
        let def = vocabulary::find("ts.split").expect("the vocabulary lists ts.split");
        let props = self.collect(def, node, &path);
        if props.needs_newer_level() {
            return self.unplaced(node, &path).map(Some);
        }
        let [first, second] = node.children[..] else {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!(
                    "{path}: a split has two panes, this one has {}",
                    node.children.len()
                ),
            ));
        };
        let split: SplitProps = reading(&props, "ts.split", &path)?;
        let share = split.share.unwrap_or_default();
        let above = Above {
            header: view.header.len(),
            inline: view.inline.is_some(),
            between: view.between.len(),
        };

        view.in_split = true;
        let placed = self.place(first, Some(&path), 0, depth + 1, &mut HashSet::new(), view);
        view.in_split = false;
        placed?;
        let second = if self.wire.nodes[second as usize].kind == "ts.detail" {
            if view.collection.is_none() {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{path}: a detail stands beside the collection whose item it shows"),
                ));
            }
            ValidPane::Detail(self.detail(second, &path, depth + 1)?)
        } else {
            let content = self.node(second, Some(&path), 1, depth + 1, &mut HashSet::new())?;
            if let Some(refusal) = self.refused.take() {
                return Err(refusal);
            }
            // A second pane that cannot be used leaves the first alone.
            let Some(content) = content else {
                return Ok(None);
            };
            ValidPane::Content(content)
        };
        view.split = Some(ValidSplit {
            path,
            share,
            above,
            second,
        });
        Ok(None)
    }

    /// The detail pane of a split. A detail that cannot be used shows the
    /// host's loading placeholder.
    fn detail(
        &mut self,
        index: u32,
        split: &str,
        depth: usize,
    ) -> Result<ValidDetail<Icon>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(split, depth, self.caps));
        }
        let node = &self.wire.nodes[index as usize];
        let placeholder = |path: String| ValidDetail {
            path,
            for_key: None,
            content: None,
        };
        let Some((_, path)) = self.key_and_path(node, Some(split), 1, &mut HashSet::new()) else {
            return Ok(placeholder(format!("{split}/#1")));
        };
        let def = vocabulary::find("ts.detail").expect("the vocabulary lists ts.detail");
        let props = self.collect(def, node, &path);
        if props.needs_newer_level() {
            self.diagnostics.push(
                DiagnosticKind::UnusableKind,
                &path,
                newer_level_detail(&node.kind),
            );
            return Ok(placeholder(path));
        }
        let detail: DetailProps = reading(&props, "ts.detail", &path)?;
        let for_key = detail
            .for_key
            .as_deref()
            .and_then(|key| usable_key(key, self.caps));
        let content = match node.children[..] {
            [] => None,
            [content] => {
                let content = self.node(content, Some(&path), 0, depth + 1, &mut HashSet::new())?;
                if let Some(refusal) = self.refused.take() {
                    return Err(refusal);
                }
                content
            }
            _ => {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{path}: a detail holds one content node"),
                ));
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
        index: u32,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<Option<Unplaced>, Refusal> {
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
        let node = &self.wire.nodes[index as usize];
        let Some((key, path)) = self.key_and_path(node, parent, position, siblings) else {
            return Ok(Some(Unplaced::Dropped));
        };
        let Some(key) = key else {
            return Err(refuse(
                RefusalKind::MissingKey,
                format!("{path}: an inline needs a key of 1 to 128 bytes"),
            ));
        };
        let def = vocabulary::find("ts.inline").expect("the vocabulary lists ts.inline");
        let props = self.collect(def, node, &path);
        if props.needs_newer_level() {
            siblings.remove(&key);
            return self.unplaced(node, &path).map(Some);
        }
        let inline: InlineProps = reading(&props, "ts.inline", &path)?;
        let title = self.line(&inline.title, &path);
        if is_blank(&title) {
            return Err(refuse(
                RefusalKind::BlankTitle,
                format!("{path}: an inline needs a title that shows something"),
            ));
        }
        let Some(actions) = self.actions(&props, &path, true) else {
            return Err(refuse(
                RefusalKind::ActionTooLarge,
                format!(
                    "{path}: an action command is over {} bytes",
                    self.caps.action_payload
                ),
            ));
        };
        let [content_index] = node.children[..] else {
            return Err(refuse(
                RefusalKind::InlineContent,
                format!(
                    "an inline view has exactly one content node, this one has {}",
                    node.children.len()
                ),
            ));
        };

        self.mode = Mode::InlineContent;
        let content = self.node(
            content_index,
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
        Ok(None)
    }

    fn place_collection(
        &mut self,
        index: u32,
        parent: Option<&str>,
        position: usize,
        depth: usize,
        siblings: &mut HashSet<String>,
        view: &mut ViewParts,
    ) -> Result<Option<Unplaced>, Refusal> {
        if view.collection.is_some() {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                "a view has at most one collection",
            ));
        }
        let node = &self.wire.nodes[index as usize];
        let Some((key, path)) = self.key_and_path(node, parent, position, siblings) else {
            return Ok(Some(Unplaced::Dropped));
        };
        let def = vocabulary::find("ts.collection").expect("the vocabulary lists ts.collection");
        let props = self.collect(def, node, &path);
        if props.needs_newer_level() {
            if let Some(key) = &key {
                siblings.remove(key);
            }
            return self.unplaced(node, &path).map(Some);
        }
        let collection: CollectionProps = reading(&props, "ts.collection", &path)?;
        let label = self.line(&collection.label, &path);
        if is_blank(&label) {
            return Err(refuse(
                RefusalKind::MissingLabel,
                format!("{path}: a collection needs a label a screen reader can name it by"),
            ));
        }
        let filter = match collection.filter {
            Some(DeclaredFilter::Matcher) => Filter::Matcher,
            _ => Filter::Gadget,
        };
        // Highlights are the host matcher's to set, unless the matcher ran
        // where the list was built and set them already.
        let matcher_applied = flag_of(node, "matcher-applied");
        let layout = match collection.layout {
            Some(Layout::Grid) if collection.row_size.is_some() => {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!("{path}: a grid's cells have a size class, not a row size"),
                ));
            }
            Some(Layout::Grid) => CollectionLayout::Grid(
                collection.cell_size.unwrap_or_default(),
                collection.aspect.unwrap_or_default(),
            ),
            _ => CollectionLayout::Rows(collection.row_size.unwrap_or_default()),
        };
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
        // A list sent whole names no total: it holds what it sent, less
        // the items past the cap. A window names the whole list's total and
        // where its items start in it.
        let window = self.window(&collection, node.children.len(), &path)?;
        let table_total = window.map_or(node.children.len(), |(total, _)| total as usize);
        let table = self.section_table(&collection, table_total, &path)?;
        let item_def = vocabulary::find("ts.item").expect("the vocabulary lists ts.item");
        let mut items = Vec::new();
        let mut cut = 0usize;
        for (position, &child) in node.children.iter().enumerate() {
            let child_node = &self.wire.nodes[child as usize];
            if child_node.kind != "ts.item" {
                return Err(refuse(
                    RefusalKind::MisplacedKind,
                    format!(
                        "{path}: a collection holds ts.item nodes, not {:?}",
                        child_node.kind
                    ),
                ));
            }
            if items.len() == self.caps.items {
                cut += 1;
                continue;
            }
            // An item that cannot be used keeps its index, so the indices
            // of the items after it and of the section table stay true.
            let slot = self
                .item(
                    item_def,
                    child,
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
        let (total, offset) = window.unwrap_or((items.len() as u32, 0));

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
        let empty = match props.values.get("empty") {
            Some(Value::Nodes(nodes)) => match nodes[..] {
                [] => None,
                [empty] => self.empty(empty, &path, depth + 1)?,
                _ => {
                    return Err(refuse(
                        RefusalKind::MisplacedKind,
                        format!("{path}: a collection has one empty state"),
                    ));
                }
            },
            _ => None,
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
        Ok(None)
    }

    /// The total and the offset of a collection sent as a window, or
    /// `None` for a list sent whole. A window its items do not fit refuses
    /// the tree, as only code can get it wrong.
    fn window(
        &mut self,
        collection: &CollectionProps,
        sent: usize,
        path: &str,
    ) -> Result<Option<(u32, u32)>, Refusal> {
        let bad = |detail: String| Err(refuse(RefusalKind::Window, format!("{path}: {detail}")));
        let Some(total) = collection.total else {
            return match collection.offset {
                Some(_) => bad("an offset needs the total of the list".to_owned()),
                None => Ok(None),
            };
        };
        let offset = collection.offset.unwrap_or(0);
        let (Ok(total), Ok(offset)) = (u32::try_from(total), u32::try_from(offset)) else {
            return bad(format!(
                "a total of {total} and an offset of {offset} name no window"
            ));
        };
        if u64::from(offset) + sent as u64 > u64::from(total) {
            return bad(format!(
                "{sent} items from item {offset} do not fit a list of {total}"
            ));
        }
        Ok(Some((total, offset)))
    }

    /// An index property of a collection, kept when it names an item of
    /// the whole list.
    fn index(&mut self, raw: Option<i64>, name: &str, total: u32, path: &str) -> Option<u32> {
        let raw = raw?;
        match u32::try_from(raw) {
            Ok(index) if index < total => Some(index),
            _ => {
                self.diagnostics.push(
                    DiagnosticKind::BadPropertyValue,
                    path,
                    format!("{name} names item {raw} of a list of {total}, it is ignored"),
                );
                None
            }
        }
    }

    /// The titled sections of a collection, as the title and the index of
    /// the first item of each, in order. `sent` is the number of items of
    /// the whole list: the total of a window, or what a whole list sent. A table that does not fit the items refuses the tree,
    /// as only code can get it wrong; a section with a blank title is
    /// dropped, and its items join the section before it.
    fn section_table(
        &mut self,
        collection: &CollectionProps,
        sent: usize,
        path: &str,
    ) -> Result<Vec<(String, usize)>, Refusal> {
        let (titles, firsts) = match (&collection.section_titles, &collection.section_firsts) {
            (None, None) => return Ok(Vec::new()),
            (Some(titles), Some(firsts)) if titles.len() == firsts.len() => (titles, firsts),
            _ => {
                return Err(refuse(
                    RefusalKind::SectionTable,
                    format!("{path}: section-titles and section-firsts name the same sections"),
                ));
            }
        };
        let mut table = Vec::with_capacity(titles.len());
        let mut previous = 0;
        for (title, &first) in titles.iter().zip(firsts) {
            let Some(first) = usize::try_from(first)
                .ok()
                .filter(|first| (previous..=sent).contains(first))
            else {
                return Err(refuse(
                    RefusalKind::SectionTable,
                    format!(
                        "{path}: a section starts at item {first}, before the section above it \
                         or past the {sent} items"
                    ),
                ));
            };
            previous = first;
            let title = self.line(title, path);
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

    /// The empty state of a collection. Its action is the collection's
    /// last stop, so a blank label refuses the tree.
    fn empty(
        &mut self,
        index: u32,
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
        let node = &self.wire.nodes[index as usize];
        if node.kind != "ts.empty" {
            return Err(refuse(
                RefusalKind::MisplacedKind,
                format!(
                    "{path}: a collection's empty state is ts.empty, not {:?}",
                    node.kind
                ),
            ));
        }
        let def = vocabulary::find("ts.empty").expect("the vocabulary lists ts.empty");
        let props = self.collect(def, node, &path);
        if props.needs_newer_level() {
            return match self.unplaced(node, &path)? {
                Unplaced::Fallback(fallback) => self.empty(fallback, collection, depth + 1),
                Unplaced::Dropped => Ok(None),
            };
        }
        let empty: EmptyProps = reading(&props, "ts.empty", &path)?;
        let title = self.line(&empty.title, &path);
        if is_blank(&title) {
            self.diagnostics.push(
                DiagnosticKind::MissingProperty,
                &path,
                "an empty state needs a title that shows something, it is dropped",
            );
            return Ok(None);
        }
        let Some(mut actions) = self.actions(&props, &path, true) else {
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
            icon: self.icon(empty.icon_kind.as_deref(), empty.icon.as_deref(), &path),
            action,
        }))
    }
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

/// Check and decode a view's tree: display nodes, at most one inline
/// before at most one collection, each standing only in vertical stacks,
/// and at most one status line.
pub fn validate_view(wire: &WireTree, caps: &Caps) -> Result<Checked<ValidView<Icon>>, Refusal> {
    check_counts(wire, caps)?;
    check_wire_rules(wire)?;

    let mut walker = walker(wire, caps, Mode::ViewContent);
    let mut parts = ViewParts::default();
    walker.place(0, None, 0, 1, &mut HashSet::new(), &mut parts)?;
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
