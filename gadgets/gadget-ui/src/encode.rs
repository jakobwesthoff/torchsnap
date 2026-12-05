// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the display tree and the inline view into the wire table.

use std::fmt;

use crate::inline::{Inline, ScoredInline};
use crate::item::{Item, Scored};
use crate::node::{FactValue, Kind, Node};
use crate::wire::{WireNode, WireTree};
use crate::{Icon, Prop, Slot, Value};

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

/// Append `node` and, after it, everything below it. Returns the index
/// the node got. A parent is always pushed before its children, so every
/// reference in the table points forward.
fn push<M>(nodes: &mut Vec<WireNode>, node: &Node<M>) -> u32 {
    let index = nodes.len() as u32;
    nodes.push(WireNode {
        kind: String::new(),
        key: node.key().map(str::to_owned),
        props: Vec::new(),
        children: Vec::new(),
    });

    let mut children = Vec::new();
    let (kind, props) = match node.kind() {
        Kind::Stack(stack) => {
            for child in &stack.children {
                children.push(push(nodes, child));
            }
            (
                "ts.stack",
                vec![
                    text_prop("axis", stack.axis.wire_name()),
                    text_prop("gap", stack.gap.wire_name()),
                    text_prop("align", stack.align.wire_name()),
                ],
            )
        }
        Kind::Divider => ("ts.divider", Vec::new()),
        Kind::Spacer => ("ts.spacer", Vec::new()),
        Kind::Text(text) => {
            let mut props = vec![
                text_prop("text", &text.content),
                text_prop("style", text.style.wire_name()),
                text_prop("tone", text.tone.wire_name()),
            ];
            if !text.highlights.is_empty() {
                let offsets = text.highlights.iter().map(|&offset| i64::from(offset));
                props.push(Prop::new("highlights", Value::Ints(offsets.collect())));
            }
            if let Some(lines) = text.max_lines {
                props.push(Prop::new("max-lines", Value::Int(i64::from(lines))));
            }
            ("ts.text", props)
        }
        Kind::Icon(icon) => {
            let mut props = icon_props(&icon.icon);
            props.push(text_prop("size", icon.size.wire_name()));
            props.push(text_prop("tone", icon.tone.wire_name()));
            ("ts.icon", props)
        }
        Kind::Badge(badge) => (
            "ts.badge",
            vec![
                text_prop("label", &badge.label),
                text_prop("tone", badge.tone.wire_name()),
            ],
        ),
        Kind::Facts(facts) => {
            let mut labels = Vec::new();
            let mut kinds = Vec::new();
            let mut values = Vec::new();
            for (label, value) in &facts.facts {
                labels.push(label.clone());
                match value {
                    FactValue::Text(text) => {
                        kinds.push("text".to_owned());
                        values.push(text.clone());
                    }
                    FactValue::Time {
                        unix_seconds,
                        style,
                    } => {
                        kinds.push(style.wire_name().to_owned());
                        values.push(unix_seconds.to_string());
                    }
                }
            }
            (
                "ts.facts",
                vec![
                    Prop::new("labels", Value::Texts(labels)),
                    Prop::new("kinds", Value::Texts(kinds)),
                    Prop::new("values", Value::Texts(values)),
                ],
            )
        }
        Kind::Progress(progress) => {
            let mut props = vec![text_prop("label", &progress.label)];
            if let Some(fraction) = progress.fraction {
                props.push(Prop::new("fraction", Value::Float(fraction)));
            }
            ("ts.progress", props)
        }
        Kind::Time(time) => (
            "ts.time",
            vec![
                Prop::new("unix-seconds", Value::Int(time.unix_seconds)),
                text_prop("style", time.style.wire_name()),
            ],
        ),
    };

    let slot = &mut nodes[index as usize];
    slot.kind = kind.to_owned();
    slot.props = props;
    slot.children = children;
    index
}

/// The properties that name an icon: its kind and its value.
pub(crate) fn icon_props(icon: &Icon) -> Vec<Prop> {
    let (kind, value) = match icon {
        Icon::HeroIcon(value) => ("hero-icon", value),
        Icon::DataUrl(value) => ("data-url", value),
        Icon::AssetIcon(value) => ("asset-icon", value),
        Icon::Emoji(value) => ("emoji", value),
        Icon::AppIcon(value) => ("app-icon", value),
    };
    vec![text_prop("icon-kind", kind), text_prop("icon", value)]
}

impl<M> Node<M> {
    /// The tree as the table the host receives.
    pub fn encode(&self) -> WireTree {
        let mut nodes = Vec::new();
        push(&mut nodes, self);
        WireTree {
            root: 0,
            nodes,
            props: Vec::new(),
        }
    }
}

/// The action properties of every filled slot, in slot order. A default
/// label has no property.
pub(crate) fn action_props<M>(
    actions: &crate::Actions<M>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<Vec<Prop>, EncodeError> {
    let mut props = Vec::new();
    for (slot, action) in actions.iter() {
        let command = messages(&action.command).map_err(|reason| EncodeError { slot, reason })?;
        let name = slot.wire_name();
        if let Some(label) = &action.label {
            props.push(text_prop(&format!("action.{name}.label"), label));
        }
        props.push(text_prop(&format!("action.{name}.command"), command));
    }
    Ok(props)
}

fn encode_inline<M>(
    inline: &Inline<M>,
    score: Option<u32>,
    messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<WireTree, EncodeError> {
    let mut props = vec![text_prop("title", inline.title_text())];
    if let Some(score) = score {
        props.push(Prop::new("score", Value::Int(i64::from(score))));
    }
    props.extend(action_props(inline.actions(), messages)?);

    let mut nodes = vec![WireNode {
        kind: "ts.inline".to_owned(),
        key: Some(inline.key().to_owned()),
        props,
        children: vec![1],
    }];
    push(&mut nodes, inline.content());
    Ok(WireTree {
        root: 0,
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
    let mut dropped = Vec::new();
    for (item, score) in items {
        let actions = match action_props(item.actions(), &mut messages) {
            Ok(actions) => actions,
            Err(error) => {
                dropped.push(DroppedRow {
                    key: item.key().to_owned(),
                    error,
                });
                continue;
            }
        };
        let mut props = vec![text_prop("title", item.title_text())];
        if let Some(score) = score {
            props.push(Prop::new("score", Value::Int(i64::from(score))));
        }
        if let Some(subtitle) = item.subtitle_text() {
            props.push(text_prop("subtitle", subtitle));
        }
        for (name, offsets) in [
            ("title-highlights", item.title_highlight_offsets()),
            ("subtitle-highlights", item.subtitle_highlight_offsets()),
        ] {
            if !offsets.is_empty() {
                let ints = offsets.iter().map(|&offset| i64::from(offset)).collect();
                props.push(Prop::new(name, Value::Ints(ints)));
            }
        }
        if !item.keyword_list().is_empty() {
            props.push(Prop::new(
                "keywords",
                Value::Texts(item.keyword_list().to_vec()),
            ));
        }
        if let Some(icon) = item.icon_ref() {
            props.extend(icon_props(icon));
        }
        props.extend(actions);
        nodes.push(WireNode {
            kind: "ts.item".to_owned(),
            key: Some(item.key().to_owned()),
            props,
            children: Vec::new(),
        });
    }

    let mut table = vec![WireNode {
        kind: "ts.results".to_owned(),
        key: None,
        props: Vec::new(),
        children: (1..=nodes.len() as u32).collect(),
    }];
    table.extend(nodes);
    EncodedResults {
        tree: WireTree {
            root: 0,
            nodes: table,
            props: Vec::new(),
        },
        dropped,
    }
}

impl<M> ScoredInline<M> {
    /// Encode and validate with the host's caps, as the host does after
    /// the call: the outcome an author's test sees is the host's.
    pub fn validate_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<crate::Checked<crate::valid::ValidInline<Icon>>, crate::Refusal> {
        let wire = self.encode_with(messages).map_err(|error| crate::Refusal {
            kind: crate::RefusalKind::ActionNotEncodable,
            detail: error.to_string(),
        })?;
        crate::validate::validate_inline(&wire, &crate::Caps::HOST)
    }
}

impl<M> Node<M> {
    /// Encode and validate as a content tree with the host's caps.
    pub fn validate(
        &self,
    ) -> Result<crate::Checked<crate::valid::ValidNode<Icon>>, crate::Refusal> {
        crate::validate::validate_content(&self.encode(), &crate::Caps::HOST)
    }
}
