// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes a tree of primitives, an inline view and a list of rows as the
//! JSON the host decodes.
//!
//! The types are the JSON's shape, so writing is serde. The one thing left
//! is the commands: a gadget's actions hold its message type, and the host
//! stores each as the text the gadget gets back, so every tree has its
//! commands converted once before it is written.

use std::fmt;

use serde::Serialize;

use crate::item::{Item, ResultItem, Results, Scored};
use crate::wire::TreeJson;
use torchsnap_ui_kit::{InlineTree, Primitive, Slot};

/// A message that could not be turned into the command string the host
/// stores, with the slot of a row's action that holds it. A tree's
/// commands stand in actionables and overlays, where the slot is not
/// known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeError {
    pub slot: Option<Slot>,
    pub reason: String,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.slot {
            Some(slot) => write!(
                f,
                "the {} action does not encode: {}",
                slot.wire_name(),
                self.reason
            ),
            None => write!(f, "a command does not encode: {}", self.reason),
        }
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
        .map_err(|(slot, reason)| EncodeError {
            slot: Some(slot),
            reason,
        })
}

fn write<T: Serialize>(value: &T) -> TreeJson {
    TreeJson::from_json(
        serde_json::to_string(value).expect("a tree holds structs and lists, which JSON can write"),
    )
}

/// A tree of primitives as the JSON the host receives. `messages` turns a
/// message into the command string the host keeps; one that does not
/// encode fails the whole tree.
pub fn encode_tree<M>(
    tree: &Primitive<M>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<TreeJson, EncodeError> {
    let tree = tree
        .try_map_commands(&mut |message: &M| messages(message))
        .map_err(|reason| EncodeError { slot: None, reason })?;
    Ok(write(&tree))
}

/// An inline view as the JSON the host receives, its actions' and its
/// content's messages turned into command strings by `messages`.
pub fn encode_inline<M>(
    inline: &InlineTree<M>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<TreeJson, EncodeError> {
    let inline = inline
        .try_map_commands(&mut |message: &M| messages(message))
        .map_err(|reason| EncodeError { slot: None, reason })?;
    Ok(write(&inline))
}

/// A row that was left out of an encoded results tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedRow {
    pub key: String,
    pub error: EncodeError,
}

/// The rows of a search response as a tree, the rows that could not be
/// encoded and how many rows the row cap left out.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedResults {
    pub tree: TreeJson,
    pub dropped: Vec<DroppedRow>,
    /// The rows past the limit of the tree, which the host would refuse it
    /// for, so they are not written.
    pub cut: usize,
}

/// Write rows into a results tree, the first
/// [`MAX_QUERY_ROWS`](crate::limits::MAX_QUERY_ROWS) of them: the rest are
/// counted in `cut`. A row whose messages do not encode is left out and
/// named in `dropped`; the others stay.
pub fn encode_results<M>(
    rows: &[Scored<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(
        rows.iter().map(|row| (&row.item, Some(row.score))),
        crate::limits::MAX_QUERY_ROWS,
        messages,
    )
}

/// Write a gadget's catalog into a results tree: one row per entry,
/// without a score, since the host scores catalog entries itself. The first
/// [`MAX_CATALOG_ENTRIES`](crate::limits::MAX_CATALOG_ENTRIES) are written;
/// the entries that do not encode are as for [`encode_results`].
pub fn encode_catalog<M>(
    entries: &[Item<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(
        entries.iter().map(|item| (item, None)),
        crate::limits::MAX_CATALOG_ENTRIES,
        messages,
    )
}

fn encode_items<'a, M: 'a>(
    items: impl Iterator<Item = (&'a Item<M>, Option<u32>)>,
    cap: usize,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    let mut rows = Vec::new();
    let mut dropped = Vec::new();
    let mut cut = 0;
    for (item, score) in items {
        if rows.len() >= cap {
            cut += 1;
            continue;
        }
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
        cut,
    }
}
