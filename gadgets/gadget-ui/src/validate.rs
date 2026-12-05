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

use unicode_segmentation::UnicodeSegmentation;

use crate::node::{Align, Axis, FactValue, Gap, IconSize, TextStyle, TimeStyle, Tone};
use crate::report::{Caps, Checked, DiagnosticKind, Diagnostics, Refusal, RefusalKind};
use crate::text::{clean_block_text, clean_text, is_blank};
use crate::valid::{ValidInline, ValidItem, ValidKind, ValidNode, ValidResults};
use crate::vocabulary::{self, HOST_LEVEL, KindDef, PropType};
use crate::wire::{WireNode, WireTree};
use crate::{Action, Actions, Icon, Prop, Slot, Value, layout};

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

/// Refuses a list property longer than the cap of one list, and returns
/// its length for the cap of the whole tree.
fn check_list_length(value: &Value, caps: &Caps, at: &str) -> Result<usize, Refusal> {
    let length = match value {
        Value::Ints(list) => list.len(),
        Value::Floats(list) => list.len(),
        Value::Texts(list) => list.len(),
        Value::Nodes(list) => list.len(),
        _ => 0,
    };
    if length > caps.list_elements {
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
        return Err(refuse(
            RefusalKind::TooManyNodes,
            format!("{} nodes, the limit is {}", wire.nodes.len(), caps.nodes),
        ));
    }
    if wire.root != 0 {
        return Err(refuse(
            RefusalKind::RootNotZero,
            format!("the root is node {}, it must be node 0", wire.root),
        ));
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
        list_elements += check_list_length(&prop.value, caps, "the tree")?;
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
            list_elements += check_list_length(&prop.value, caps, &at)?;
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

    fn float(&self, name: &str) -> Option<f64> {
        match self.values.get(name) {
            Some(Value::Float(float)) => Some(*float),
            _ => None,
        }
    }

    fn text_owned(&self, name: &str) -> Option<String> {
        self.text(name).map(str::to_owned)
    }

    fn texts(&self, name: &str) -> Option<&'a [String]> {
        match self.values.get(name) {
            Some(Value::Texts(texts)) => Some(texts),
            _ => None,
        }
    }

    fn ints(&self, name: &str) -> Option<&'a [i64]> {
        match self.values.get(name) {
            Some(Value::Ints(ints)) => Some(ints),
            _ => None,
        }
    }

    fn named<T>(&self, name: &str, from_name: fn(&str) -> Option<T>, default: T) -> T {
        self.text(name).and_then(from_name).unwrap_or(default)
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

fn too_deep(index: u32, depth: usize, caps: &Caps) -> Refusal {
    refuse(
        RefusalKind::TooDeep,
        format!(
            "node {index} is at depth {depth}, counting each fallback as a level, \
             the limit is {}",
            caps.depth
        ),
    )
}

/// Why a node cannot be drawn. The walk then looks for a fallback.
enum Unusable {
    Unknown,
    Level,
    /// A required property is absent. Reported where it was found, with
    /// the property's name.
    Missing,
}

/// What the tree under the walk is for. An inline's content may hold
/// display nodes only, and no actions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Content,
    InlineContent,
}

struct Walker<'a> {
    wire: &'a WireTree,
    caps: &'a Caps,
    mode: Mode,
    diagnostics: Diagnostics,
    /// A refusal found below a container: `children` cannot return it, so the walk parks it here and `validate_content` reports it.
    refused: Option<Refusal>,
}

fn cut_graphemes(text: &str, limit: usize) -> Option<String> {
    let mut graphemes = text.graphemes(true);
    let kept: Vec<&str> = graphemes.by_ref().take(limit).collect();
    graphemes.next()?;
    // The ellipsis takes the place of the last kept grapheme, so the cut
    // line is exactly `limit` graphemes long.
    let mut cut: String = kept[..limit - 1].concat();
    cut.push('…');
    Some(cut)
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
            return Err(too_deep(index, depth, self.caps));
        }
        let wire_node = &self.wire.nodes[index as usize];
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

        // A diagnostic needs the path before the key is known to be
        // good, so the path uses the cleaned key when it has one.
        let cleaned_key = wire_node.key.as_deref().map(clean_text);
        let segment = match &cleaned_key {
            Some(key) if !key.is_empty() => path_segment(key),
            _ => format!("#{position}"),
        };
        let path = match parent {
            None if cleaned_key.as_deref().is_some_and(|key| !key.is_empty()) => {
                format!("/{segment}")
            }
            None => "/".to_owned(),
            Some("/") => format!("/{segment}"),
            Some(parent) => format!("{parent}/{segment}"),
        };

        let key = match cleaned_key {
            None => None,
            Some(key) => {
                if key.is_empty() || is_blank(&key) || key.len() > self.caps.key_bytes {
                    self.diagnostics.push(
                        DiagnosticKind::KeyRejected,
                        &path,
                        "a key must be 1 to 128 bytes after cleaning, the node is dropped",
                    );
                    return Ok(None);
                }
                if !siblings.insert(key.clone()) {
                    self.diagnostics.push(
                        DiagnosticKind::DuplicateKey,
                        &path,
                        format!(
                            "the key {key:?} is used by an earlier sibling, the node is dropped"
                        ),
                    );
                    return Ok(None);
                }
                Some(key)
            }
        };

        let why = match self.decode(wire_node, &path, depth) {
            Ok(Some(kind)) => return Ok(Some(ValidNode { key, path, kind })),
            Ok(None) => return Ok(None),
            Err(why) => why,
        };
        match why {
            Unusable::Unknown => self.diagnostics.push(
                DiagnosticKind::UnknownKind,
                &path,
                format!("the kind {:?} is not known", wire_node.kind),
            ),
            Unusable::Level => self.diagnostics.push(
                DiagnosticKind::UnusableKind,
                &path,
                newer_level_detail(&wire_node.kind),
            ),
            Unusable::Missing => {}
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
                format!("{path}: a required node is unusable"),
            ));
        }
        Ok(None)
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
        if vocabulary::PLACEMENT_KINDS.contains(&def.kind) {
            return Err(Unusable::Unknown);
        }
        let props = self.collect(def, node, path);
        if props.needs_newer_level() {
            return Err(Unusable::Level);
        }
        for prop in def.props {
            if prop.required && !props.values.contains_key(prop.name) {
                self.diagnostics.push(
                    DiagnosticKind::MissingProperty,
                    path,
                    format!("{} needs the property {:?}", def.kind, prop.name),
                );
                return Err(Unusable::Missing);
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
            "ts.stack" => ValidKind::Stack {
                axis: props.named("axis", Axis::from_wire_name, Axis::Vertical),
                gap: props.named("gap", Gap::from_wire_name, Gap::Small),
                align: props.named("align", Align::from_wire_name, Align::Start),
                children: self.children(node, path, depth),
            },
            "ts.divider" => ValidKind::Divider,
            "ts.spacer" => ValidKind::Spacer,
            "ts.text" => self.text(props, path),
            "ts.icon" => {
                let icon_kind = props.text("icon-kind").expect("a required property");
                let value = props.text("icon").expect("a required property");
                let icon = Icon::from_wire(icon_kind, value);
                ValidKind::Icon {
                    icon,
                    size: props.named("size", IconSize::from_wire_name, IconSize::Regular),
                    tone: props.named("tone", Tone::from_wire_name, Tone::Normal),
                }
            }
            "ts.badge" => ValidKind::Badge {
                label: self.line(props.text("label").expect("a required property"), path),
                tone: props.named("tone", Tone::from_wire_name, Tone::Normal),
            },
            "ts.facts" => ValidKind::Facts {
                facts: self.facts(props, path),
            },
            "ts.progress" => ValidKind::Progress {
                label: self.line(props.text("label").expect("a required property"), path),
                fraction: props
                    .float("fraction")
                    .map(|fraction| self.fraction(fraction, path)),
            },
            "ts.time" => {
                let unix_seconds = props.int("unix-seconds").expect("a required property");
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
                    style: props.named("style", TimeStyle::from_wire_name, TimeStyle::Relative),
                }
            }
            other => unreachable!("the vocabulary lists {other:?} without a decoder"),
        })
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
                path: if path == "/" {
                    "/more".to_owned()
                } else {
                    format!("{path}/more")
                },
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

    fn text(&mut self, props: &Props<'a>, path: &str) -> ValidKind<Icon> {
        let cleaned = clean_block_text(props.text("text").expect("a required property"));
        let content = match cut_block(&cleaned, self.caps.block_chars) {
            Some(cut) => {
                self.diagnostics.push(
                    DiagnosticKind::TextCut,
                    path,
                    format!("block text is cut at {} characters", self.caps.block_chars),
                );
                cut
            }
            None => cleaned,
        };

        let length = content.encode_utf16().count();
        let offsets = props.ints("highlights").unwrap_or_default();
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

        let max_lines = match props.int("max-lines") {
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
            style: props.named("style", TextStyle::from_wire_name, TextStyle::Body),
            tone: props.named("tone", Tone::from_wire_name, Tone::Normal),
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

    fn facts(&mut self, props: &Props<'a>, path: &str) -> Vec<(String, FactValue)> {
        let labels = props.texts("labels").expect("a required property");
        let values = props.texts("values").expect("a required property");
        let kinds = props.texts("kinds").unwrap_or_default();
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
        Some(root) => Ok(walker.diagnostics.finish(root)),
        None => Err(refuse(
            RefusalKind::RootUnusable,
            "the root node cannot be used",
        )),
    }
}

impl<'a> Walker<'a> {
    /// The actions a `ts.inline` or `ts.item` node carries. `None` when
    /// a command is over the payload cap: the caller decides whether
    /// that refuses the tree or drops the row.
    fn actions(&mut self, props: &Props<'a>, path: &str) -> Option<Actions<String>> {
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
            let action = match label {
                Some(label) => Action::labeled(label, command),
                None => Action::new(command),
            };
            match slot {
                Slot::Primary => actions.primary = Some(action),
                Slot::Secondary => actions.secondary = Some(action),
                Slot::Copy => actions.copy = Some(action),
                Slot::Reveal => actions.reveal = Some(action),
                Slot::Delete => actions.delete = Some(action),
                Slot::OpenSettings => actions.open_settings = Some(action),
            }
        }
        Some(actions)
    }

    /// Report what only a view's list draws when it reaches a search
    /// response: an item's accessories and a slot's destructive flag. The
    /// result list confirms no action, so the flag is not honoured there
    /// and the action runs as it would without it.
    fn ignore_view_only(&mut self, props: &Props<'a>, path: &str) {
        let found = props.values.iter().any(|(name, value)| {
            *name == "accessories"
                || (name.ends_with(".destructive") && **value == Value::Flag(true))
        });
        if found {
            self.diagnostics.push(
                DiagnosticKind::ViewOnly,
                path,
                "accessories and destructive flags take effect only in a view, they are ignored here",
            );
        }
    }

    fn offsets(&mut self, props: &Props<'a>, name: &str, text: &str, path: &str) -> Vec<u32> {
        let length = text.encode_utf16().count();
        let given = props.ints(name).unwrap_or_default();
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
            return Err(too_deep(index, depth, self.caps));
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

    let title = walker.line(props.text("title").unwrap_or_default(), path);
    if is_blank(&title) {
        return Err(refuse(
            RefusalKind::BlankTitle,
            "an inline view needs a title that shows something",
        ));
    }
    walker.ignore_view_only(&props, path);
    let score = props
        .int("score")
        .map_or(0, |score| score.clamp(0, MAX_INLINE_SCORE));
    let Some(actions) = walker.actions(&props, path) else {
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
    let Some(content) = content? else {
        return Err(refuse(
            RefusalKind::InlineContent,
            "the content node of the inline view cannot be used",
        ));
    };

    let natural =
        layout::estimate_valid_height(&content, &layout::HOST) + 2.0 * layout::HOST.frame_padding_y;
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
        if let Some(item) = walker.item(def, index, &path, 1, &mut keys)? {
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

impl<'a> Walker<'a> {
    /// One row. A row that cannot be used is dropped with a diagnostic,
    /// as user data can be bad in ways code cannot prevent. A row of a
    /// newer vocabulary level follows the rule of a node in the walk: its
    /// fallback stands in, else a `required` row refuses the tree, else
    /// it is dropped.
    fn item(
        &mut self,
        def: &'static KindDef,
        index: u32,
        position_path: &str,
        depth: usize,
        keys: &mut HashSet<String>,
    ) -> Result<Option<ValidItem<Icon>>, Refusal> {
        if depth > self.caps.depth {
            return Err(too_deep(index, depth, self.caps));
        }
        let node = &self.wire.nodes[index as usize];
        if node.kind != "ts.item" {
            self.diagnostics.push(
                DiagnosticKind::MisplacedKind,
                position_path,
                format!(
                    "a results tree holds ts.item nodes, {:?} is dropped",
                    node.kind
                ),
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
        let path = format!("/{key}");
        if !keys.insert(key.clone()) {
            self.diagnostics.push(
                DiagnosticKind::DuplicateKey,
                &path,
                format!("the key {key:?} is used by an earlier row, the row is dropped"),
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
                return self.item(def, fallback, position_path, depth + 1, keys);
            }
            if flag_of(node, "required") {
                return Err(refuse(
                    RefusalKind::RequiredNodeUnusable,
                    format!("{path}: a required row is unusable"),
                ));
            }
            return Ok(None);
        }
        let title = self.line(props.text("title").unwrap_or_default(), &path);
        if is_blank(&title) {
            self.diagnostics.push(
                DiagnosticKind::MissingProperty,
                &path,
                "a row needs a title that shows something, the row is dropped",
            );
            return Ok(None);
        }
        self.ignore_view_only(&props, &path);
        let Some(actions) = self.actions(&props, &path) else {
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

        let subtitle = props.text("subtitle").map(|text| self.line(text, &path));
        let title_highlights = self.offsets(&props, "title-highlights", &title, &path);
        let subtitle_highlights = self.offsets(
            &props,
            "subtitle-highlights",
            subtitle.as_deref().unwrap_or_default(),
            &path,
        );
        let keywords = props
            .texts("keywords")
            .unwrap_or_default()
            .iter()
            .map(|keyword| self.line(keyword, &path))
            .collect();
        let icon = match (props.text("icon-kind"), props.text("icon")) {
            (Some(kind), Some(value)) => Icon::from_wire(kind, value),
            (None, None) => None,
            _ => {
                self.diagnostics.push(
                    DiagnosticKind::MissingProperty,
                    &path,
                    "icon-kind and icon belong together, the icon is dropped",
                );
                None
            }
        };

        Ok(Some(ValidItem {
            key,
            title,
            subtitle,
            score: u32::try_from(props.int("score").unwrap_or(0).max(0)).unwrap_or(u32::MAX),
            title_highlights,
            subtitle_highlights,
            keywords,
            icon,
            actions,
        }))
    }
}
