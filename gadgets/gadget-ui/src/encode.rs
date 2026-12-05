// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the display tree, the inline view and a list of rows as the
//! JSON the host decodes.
//!
//! The tree's types are the JSON's shape, so writing is serde. The one
//! thing left is the commands: a gadget's actions hold its message type,
//! and the host stores each as the text the gadget gets back, so every
//! tree passes `map_commands` once before it is written.

use std::fmt;

use serde::Serialize;

use crate::Never;
use crate::inline::{Inline, ScoredInline};
use crate::item::{Item, ResultItem, Results, Scored};
use crate::node::Node;
use crate::wire::TreeJson;
use torchsnap_ui_kit::Slot;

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

/// What turns an action's message into the command the host stores.
pub(crate) type Convert<'a, M, D> = dyn FnMut(&M) -> Result<D, String> + 'a;

/// `actions` with every command turned into another by `convert`. A
/// command that does not convert fails the set and names its slot.
pub(crate) fn map_actions<M, D>(
    actions: &torchsnap_ui_kit::Actions<M>,
    convert: &mut Convert<'_, M, D>,
) -> Result<torchsnap_ui_kit::Actions<D>, EncodeError> {
    actions
        .try_map(convert)
        .map_err(|(slot, reason)| EncodeError { slot, reason })
}

fn write<T: Serialize>(value: &T) -> TreeJson {
    TreeJson::from_json(
        serde_json::to_string(value).expect("a tree holds structs and lists, which JSON can write"),
    )
}

impl<M> Node<M> {
    /// The tree as the JSON the host receives. `messages` turns an
    /// action's message into the command string the host keeps; a
    /// message that does not encode fails the whole tree.
    pub fn encode_with(
        &self,
        mut messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<TreeJson, EncodeError> {
        Ok(write(&self.map_commands(&mut messages)?))
    }
}

impl Node<Never> {
    /// The tree as the JSON the host receives. Content holds no action,
    /// so encoding cannot fail.
    pub fn encode(&self) -> TreeJson {
        self.encode_with(|never| match *never {})
            .expect("content holds no message to encode")
    }
}

impl Node<Never> {
    /// The tree as a node of any command type. Content holds no action,
    /// so there is no command to turn.
    pub fn widen<C>(&self) -> Node<C> {
        self.map_commands(&mut |never: &Never| match *never {})
            .expect("content holds no message to convert")
    }
}

impl<M> Inline<M> {
    /// The inline as JSON, without a score. `messages` turns an action's
    /// message into the command string the host keeps.
    pub fn encode_with(
        &self,
        mut messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<TreeJson, EncodeError> {
        let inline = self.map_commands(&mut messages)?;
        Ok(write(&ScoredInline { score: 0, inline }))
    }
}

impl<M> ScoredInline<M> {
    /// The inline as JSON, with its score.
    pub fn encode_with(
        &self,
        mut messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<TreeJson, EncodeError> {
        let inline = self.inline.map_commands(&mut messages)?;
        Ok(write(&ScoredInline {
            score: self.score,
            inline,
        }))
    }
}

/// A row that was left out of an encoded results tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedRow {
    pub key: String,
    pub error: EncodeError,
}

/// The rows of a search response as a tree, and the rows that could
/// not be encoded.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedResults {
    pub tree: TreeJson,
    pub dropped: Vec<DroppedRow>,
}

/// Write rows into a results tree. A row whose messages do not encode is
/// left out and named in `dropped`; the others stay.
pub fn encode_results<M>(
    rows: &[Scored<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(
        rows.iter().map(|row| (&row.item, Some(row.score))),
        messages,
    )
}

/// Write a gadget's catalog into a results tree: one row per entry,
/// without a score, since the host scores catalog entries itself. An entry
/// whose messages do not encode is left out and named in `dropped`; the
/// others stay.
pub fn encode_catalog<M>(
    entries: &[Item<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(entries.iter().map(|item| (item, None)), messages)
}

fn encode_items<'a, M: 'a>(
    items: impl Iterator<Item = (&'a Item<M>, Option<u32>)>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    let mut rows = Vec::new();
    let mut dropped = Vec::new();
    for (item, score) in items {
        match item.map_commands(&mut messages) {
            Ok(item) => rows.push(ResultItem { score, item }),
            Err(error) => dropped.push(DroppedRow {
                key: item.key().to_owned(),
                error,
            }),
        }
    }
    EncodedResults {
        tree: write(&Results { items: rows }),
        dropped,
    }
}
