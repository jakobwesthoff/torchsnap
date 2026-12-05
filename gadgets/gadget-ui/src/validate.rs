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
use crate::valid::{ValidKind, ValidNode};
use crate::vocabulary::{self, HOST_LEVEL, KindDef, PropType};
use crate::wire::{WireNode, WireTree};
use crate::{Icon, Prop, Value};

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

fn check_list_length(value: &Value, caps: &Caps, at: &str) -> Result<(), Refusal> {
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
        check_list_length(&prop.value, caps, "the tree")?;
        text_bytes += prop.name.len() + value_text_bytes(&prop.value);
    }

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
            check_list_length(&prop.value, caps, &at)?;
            text_bytes += prop.name.len() + value_text_bytes(&prop.value);
        }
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
}

/// Why a node cannot be drawn. The walk then looks for a fallback.
enum Unusable {
    Unknown,
    Level,
    /// A required property is absent. Reported where it was found, with
    /// the property's name.
    Missing,
}

struct Walker<'a> {
    wire: &'a WireTree,
    caps: &'a Caps,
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
        if depth > self.caps.depth {
            return Err(refuse(
                RefusalKind::TooDeep,
                format!(
                    "node {index} is at depth {depth}, the limit is {}",
                    self.caps.depth
                ),
            ));
        }
        let wire_node = &self.wire.nodes[index as usize];

        // A diagnostic needs the path before the key is known to be
        // good, so the path uses the cleaned key when it has one.
        let cleaned_key = wire_node.key.as_deref().map(clean_text);
        let segment = match &cleaned_key {
            Some(key) if !key.is_empty() => key.clone(),
            _ => position.to_string(),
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
                format!(
                    "{} needs a newer vocabulary level than {HOST_LEVEL}",
                    wire_node.kind
                ),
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
            return self.node(fallback, parent, position, depth, siblings);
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
        let props = self.collect(def, node, path);
        if props
            .int("requires-ui")
            .is_some_and(|level| level > i64::from(HOST_LEVEL))
        {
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
                let value = props.text("icon").expect("a required property").to_owned();
                let icon = match icon_kind {
                    "hero-icon" => Icon::HeroIcon(value),
                    "data-url" => Icon::DataUrl(value),
                    "asset-icon" => Icon::AssetIcon(value),
                    "emoji" => Icon::Emoji(value),
                    "app-icon" => Icon::AppIcon(value),
                    other => unreachable!("icon-kind is a closed set, got {other:?}"),
                };
                ValidKind::Icon {
                    icon: Some(icon),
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
        let mut facts = Vec::new();
        for (position, (label, value)) in labels.iter().zip(values).enumerate() {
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

/// Check and decode a content tree: the nodes of the display
/// vocabulary below a root of any of its kinds.
pub fn validate_content(wire: &WireTree, caps: &Caps) -> Result<Checked<ValidNode<Icon>>, Refusal> {
    check_counts(wire, caps)?;
    check_wire_rules(wire)?;

    let mut walker = Walker {
        wire,
        caps,
        diagnostics: Diagnostics::default(),
        refused: None,
    };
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
