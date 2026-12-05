// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the display tree and the inline view into the wire table.

use std::fmt;

use crate::inline::{Inline, ScoredInline};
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
