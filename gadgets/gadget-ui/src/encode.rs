// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the display tree and the inline view into the wire table.

use std::fmt;

use crate::declare::{
    BadgeProps, CodeProps, CollectionProps, DetailProps, EmptyProps, FactsProps, GroupProps,
    IconProps, ImageProps, InlineProps, ItemProps, MarkdownProps, ProgressProps, SplitProps,
    StackProps, StatusProps, TextProps, TimeProps, icon_parts,
};
use crate::inline::{Inline, ScoredInline};
use crate::item::{Accessory, Item, Scored};
use crate::node::{CollectionNode, Kind, Node};
use crate::props::to_props;
use crate::wire::{WireNode, WireTree};
use crate::{Action, Never, Prop, Slot, Value};

/// A message of an inline's action that could not be turned into the
/// command string the host stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeError {
    pub slot: Slot,
    pub reason: String,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the {} action does not encode: {}",
            self.slot.wire_name(),
            self.reason
        )
    }
}

impl std::error::Error for EncodeError {}

fn text_prop(name: &str, value: impl Into<String>) -> Prop {
    Prop::new(name, Value::Text(value.into()))
}

/// What turns an action's message into the command string the host
/// stores.
type Messages<'a, M> = dyn FnMut(&M) -> Result<String, String> + 'a;

/// Append a node of `kind` with no properties yet and return its index.
/// A parent is always pushed before its children, so every reference in
/// the table points forward.
fn reserve(nodes: &mut Vec<WireNode>, kind: &str, key: Option<&str>) -> u32 {
    let index = nodes.len() as u32;
    nodes.push(WireNode {
        kind: kind.to_owned(),
        key: key.map(str::to_owned),
        props: Vec::new(),
        children: Vec::new(),
    });
    index
}

/// Append `node` and, after it, everything below it. Returns the index
/// the node got.
fn push<M>(
    nodes: &mut Vec<WireNode>,
    node: &Node<M>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    match node.kind() {
        Kind::Inline(inline) => return push_inline(nodes, inline, None, messages),
        Kind::Collection(collection) => {
            return push_collection(nodes, node.key(), collection, messages);
        }
        _ => {}
    }

    let index = reserve(nodes, "", node.key());
    let mut children = Vec::new();
    // What a node writes comes from its kind's declaration in `declare`;
    // this match adds the children, which a property list cannot hold.
    let (kind, props) = match node.kind() {
        Kind::Stack(stack) => {
            for child in &stack.children {
                children.push(push(nodes, child, messages)?);
            }
            ("ts.stack", to_props(&StackProps::from(stack)))
        }
        Kind::Group(group) => {
            for child in &group.children {
                children.push(push(nodes, child, messages)?);
            }
            ("ts.group", to_props(&GroupProps::from(group)))
        }
        Kind::Divider => ("ts.divider", Vec::new()),
        Kind::Spacer => ("ts.spacer", Vec::new()),
        Kind::Text(text) => ("ts.text", to_props(&TextProps::from(text))),
        Kind::Icon(icon) => ("ts.icon", to_props(&IconProps::from(icon))),
        Kind::Badge(badge) => ("ts.badge", to_props(&BadgeProps::from(badge))),
        Kind::Facts(facts) => ("ts.facts", to_props(&FactsProps::from(facts))),
        Kind::Progress(progress) => ("ts.progress", to_props(&ProgressProps::from(progress))),
        Kind::Time(time) => ("ts.time", to_props(&TimeProps::from(time))),
        Kind::Empty(empty) => ("ts.empty", to_props(&EmptyProps::from(empty))),
        Kind::Status(status) => ("ts.status", to_props(&StatusProps::from(status))),
        Kind::Split(split) => {
            children.push(push(nodes, &split.first, messages)?);
            children.push(push(nodes, &split.second, messages)?);
            ("ts.split", to_props(&SplitProps::from(split)))
        }
        Kind::Detail(detail) => {
            if let Some(content) = &detail.content {
                children.push(push(nodes, content, messages)?);
            }
            ("ts.detail", to_props(&DetailProps::from(detail)))
        }
        Kind::Scroll(scroll) => {
            children.push(push(nodes, &scroll.child, messages)?);
            ("ts.scroll", Vec::new())
        }
        Kind::Code(code) => ("ts.code", to_props(&CodeProps::from(code))),
        Kind::Markdown(markdown) => ("ts.markdown", to_props(&MarkdownProps::from(markdown))),
        Kind::Image(image) => ("ts.image", to_props(&ImageProps::from(image))),
        Kind::Inline(_) | Kind::Collection(_) => unreachable!("pushed above"),
    };

    let slot = &mut nodes[index as usize];
    slot.kind = kind.to_owned();
    slot.props = props;
    slot.children = children;
    Ok(index)
}

/// A collection: its items as children in the gadget's order, its section
/// table and its empty state as properties.
fn push_collection<M>(
    nodes: &mut Vec<WireNode>,
    key: Option<&str>,
    collection: &CollectionNode<M>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    let index = reserve(nodes, "ts.collection", key);
    // The section table rides on the collection and not among the
    // children, so a list sent in part still names all of its sections.
    // Sections that hold no item are written all the same; the host drops
    // them.
    let mut props = to_props(&CollectionProps::from(collection));
    let mut children = Vec::new();
    for item in &collection.items {
        children.push(push_item(nodes, item, None, messages)?);
    }

    if let Some(empty) = &collection.empty {
        let at = reserve(nodes, "ts.empty", None);
        let mut empty_props = to_props(&EmptyProps::from(empty));
        if let Some(action) = &collection.empty_action {
            empty_props.extend(slot_props(Slot::Primary, action, messages)?);
        }
        nodes[at as usize].props = empty_props;
        props.push(Prop::new("empty", Value::Nodes(vec![at])));
    }

    let slot = &mut nodes[index as usize];
    slot.props = props;
    slot.children = children;
    Ok(index)
}

/// A row: a `ts.item` node, then the leaf nodes of its accessories, which
/// its `accessories` property names.
fn push_item<M>(
    nodes: &mut Vec<WireNode>,
    item: &Item<M>,
    score: Option<u32>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    let actions = action_props(item.actions(), &mut *messages)?;
    let icon = item.icon_ref().map(icon_parts);
    let mut props = to_props(&ItemProps {
        title: item.title_text().to_owned(),
        score: score.map(i64::from),
        subtitle: item.subtitle_text().map(str::to_owned),
        title_highlights: item
            .title_highlight_offsets()
            .iter()
            .map(|&offset| offset.into())
            .collect(),
        subtitle_highlights: item
            .subtitle_highlight_offsets()
            .iter()
            .map(|&offset| offset.into())
            .collect(),
        keywords: item.keyword_list().to_vec(),
        icon_kind: icon.map(|(kind, _)| kind.to_owned()),
        icon: icon.map(|(_, value)| value.to_owned()),
    });
    props.extend(actions);

    let index = reserve(nodes, "ts.item", Some(item.key()));
    let accessories: Vec<u32> = item
        .accessory_list()
        .iter()
        .map(|accessory| push_accessory(nodes, accessory))
        .collect();
    if !accessories.is_empty() {
        props.push(Prop::new("accessories", Value::Nodes(accessories)));
    }
    if let Some(cell) = item.cell_ref() {
        let at = push(nodes, cell.content(), &mut |never| match *never {})?;
        props.push(Prop::new("cell", Value::Nodes(vec![at])));
    }
    nodes[index as usize].props = props;
    Ok(index)
}

/// An accessory as the leaf node of its kind, with the defaults the host
/// draws an accessory with.
fn push_accessory(nodes: &mut Vec<WireNode>, accessory: &Accessory) -> u32 {
    let (kind, props) = match accessory {
        Accessory::Text(text) => ("ts.text", to_props(&TextProps::accessory(text))),
        Accessory::Time { unix_seconds } => (
            "ts.time",
            to_props(&TimeProps {
                unix_seconds: *unix_seconds,
                style: None,
            }),
        ),
        Accessory::Badge { label, tone } => (
            "ts.badge",
            to_props(&BadgeProps {
                label: label.clone(),
                tone: Some(*tone),
            }),
        ),
        Accessory::Icon { icon, label } => (
            "ts.icon",
            to_props(&IconProps::accessory(icon, label.as_ref())),
        ),
    };
    let index = reserve(nodes, kind, None);
    nodes[index as usize].props = props;
    index
}

impl<M> Node<M> {
    /// The tree as the table the host receives. `messages` turns an
    /// action's message into the command string the host keeps; a
    /// message that does not encode fails the whole tree.
    pub fn encode_with(
        &self,
        mut messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<WireTree, EncodeError> {
        let mut nodes = Vec::new();
        push(&mut nodes, self, &mut messages)?;
        Ok(WireTree {
            nodes,
            props: Vec::new(),
        })
    }
}

impl Node<Never> {
    /// The tree as the table the host receives. Content holds no action,
    /// so encoding cannot fail.
    pub fn encode(&self) -> WireTree {
        self.encode_with(|never| match *never {})
            .expect("content holds no message to encode")
    }
}

/// The properties of one filled slot. A default label has no property, and
/// neither has an action that is not destructive.
fn slot_props<M>(
    slot: Slot,
    action: &Action<M>,
    messages: &mut Messages<'_, M>,
) -> Result<Vec<Prop>, EncodeError> {
    let command = messages(&action.command).map_err(|reason| EncodeError { slot, reason })?;
    let name = slot.wire_name();
    let mut props = Vec::new();
    if let Some(label) = &action.label {
        props.push(text_prop(&format!("action.{name}.label"), label));
    }
    props.push(text_prop(&format!("action.{name}.command"), command));
    if action.destructive {
        props.push(Prop::new(
            format!("action.{name}.destructive"),
            Value::Flag(true),
        ));
    }
    Ok(props)
}

/// The action properties of every filled slot, in slot order.
pub(crate) fn action_props<M>(
    actions: &crate::Actions<M>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<Vec<Prop>, EncodeError> {
    let mut props = Vec::new();
    for (slot, action) in actions.iter() {
        props.extend(slot_props(slot, action, &mut messages)?);
    }
    Ok(props)
}

/// An inline: a `ts.inline` node with its title, score and actions as
/// properties, and its content as the one child.
fn push_inline<M>(
    nodes: &mut Vec<WireNode>,
    inline: &Inline<M>,
    score: Option<u32>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    let mut props = to_props(&InlineProps {
        title: inline.title_text().to_owned(),
        score: score.map(i64::from),
    });
    props.extend(action_props(inline.actions(), &mut *messages)?);

    let index = reserve(nodes, "ts.inline", Some(inline.key()));
    let content = push(nodes, inline.content(), &mut |never| match *never {})?;
    let slot = &mut nodes[index as usize];
    slot.props = props;
    slot.children = vec![content];
    Ok(index)
}

fn encode_inline<M>(
    inline: &Inline<M>,
    score: Option<u32>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<WireTree, EncodeError> {
    let mut nodes = Vec::new();
    push_inline(&mut nodes, inline, score, &mut messages)?;
    Ok(WireTree {
        nodes,
        props: Vec::new(),
    })
}

impl<M> Inline<M> {
    /// The inline as a table, without a score. `messages` turns an
    /// action's message into the command string the host keeps.
    pub fn encode_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<WireTree, EncodeError> {
        encode_inline(self, None, messages)
    }
}

impl<M> ScoredInline<M> {
    /// The inline as a table, with its score.
    pub fn encode_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<WireTree, EncodeError> {
        encode_inline(&self.inline, Some(self.score), messages)
    }
}

/// A row that was left out of an encoded results tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedRow {
    pub key: String,
    pub error: EncodeError,
}

/// The rows of a search response as a table, and the rows that could
/// not be encoded.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedResults {
    pub tree: WireTree,
    pub dropped: Vec<DroppedRow>,
}

/// Write rows into a `ts.results` table. A row whose messages do not
/// encode is left out and named in `dropped`; the others stay.
pub fn encode_results<M>(
    rows: &[Scored<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(
        rows.iter().map(|row| (&row.item, Some(row.score))),
        messages,
    )
}

/// Write a gadget's catalog into a `ts.results` table: one `ts.item` per
/// entry, without a `score`, since the host scores catalog entries
/// itself. An entry whose messages do not encode is left out and named in
/// `dropped`; the others stay.
pub fn encode_catalog<M>(
    entries: &[Item<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(entries.iter().map(|item| (item, None)), messages)
}

/// The `ts.results` table of `items`, each with its score if it has one.
fn encode_items<'a, M: 'a>(
    items: impl Iterator<Item = (&'a Item<M>, Option<u32>)>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    let mut nodes = Vec::new();
    reserve(&mut nodes, "ts.results", None);
    let mut rows = Vec::new();
    let mut dropped = Vec::new();
    for (item, score) in items {
        // `push_item` fails before it appends anything, so a dropped row
        // leaves no node behind.
        match push_item(&mut nodes, item, score, &mut messages) {
            Ok(index) => rows.push(index),
            Err(error) => dropped.push(DroppedRow {
                key: item.key().to_owned(),
                error,
            }),
        }
    }
    nodes[0].children = rows;
    EncodedResults {
        tree: WireTree {
            nodes,
            props: Vec::new(),
        },
        dropped,
    }
}
