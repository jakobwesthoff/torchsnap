// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A query answer as the host takes it: encoded as the SDK sends it and
//! checked as the host checks it, with the host's caps.

use super::pictures::warn_about_blobs;
use serde::Serialize;
use torchsnap_gadget_ui::QueryResponse;
use torchsnap_gadget_ui::ui::{InlineTree, Primitive};
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::{Caps, Refusal, RefusalKind, ValidResults};
use torchsnap_gadget_ui_host::{FromWire, Root};
use torchsnap_ui_kit::Icon;

use crate::data;

/// What the host makes of a query answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Validated {
    /// The rows; `None` when the answer takes no part in the list.
    pub rows: Option<ValidResults<Icon>>,
    /// The inline view, if the answer offers one, with its commands as the
    /// strings the host keeps.
    pub inline: Option<InlineTree<String>>,
}

/// Check `response` as the host does after the gadget's `query`: the
/// rows tree and the inline view, each with [`Caps::HOST`]. A refused
/// tree is the host's refusal, with the rule it broke; the host then shows
/// none of that tree.
pub fn validate<M: Serialize>(response: &QueryResponse<M>) -> Result<Validated, Refusal> {
    let trees = checked_trees(response)?;
    Ok(Validated {
        rows: trees.rows,
        inline: trees.inline,
    })
}

/// Both trees of a query answer as the host checked them.
pub(super) struct CheckedTrees {
    pub rows: Option<ValidResults<Icon>>,
    pub inline: Option<InlineTree<String>>,
}

/// Encode and check both trees of `response` with [`Caps::HOST`].
pub(super) fn checked_trees<M: Serialize>(
    response: &QueryResponse<M>,
) -> Result<CheckedTrees, Refusal> {
    let rows = match &response.results {
        None => None,
        Some(rows) => {
            let encoded = model::encode_results(rows, |message| data::encode(message));
            if let Some(dropped) = encoded.dropped.first() {
                return Err(Refusal {
                    kind: RefusalKind::ActionNotEncodable,
                    detail: format!("the row `{}`: {}", dropped.key, dropped.error),
                });
            }
            Some(model::validate_results(&encoded.tree, &Caps::ANSWER)?)
        }
    };
    let inline = match &response.inline {
        None => None,
        Some(inline) => {
            let tree = torchsnap_gadget_ui::encode_inline(inline, |message| data::encode(message))
                .map_err(|error| Refusal {
                    kind: RefusalKind::ActionNotEncodable,
                    detail: format!("the inline view: {error}"),
                })?;
            let checked = InlineTree::from_wire(&tree, Root::Inline, &Caps::HOST)?;
            warn_about_blobs(&checked.content);
            Some(checked)
        }
    };
    Ok(CheckedTrees { rows, inline })
}

/// The inline view as the JSON the host receives, indented: every node
/// with its props, the actions' messages as the JSON the SDK sends. For
/// snapshot tests of a gadget's inline view.
pub fn dump<M: Serialize>(inline: &InlineTree<M>) -> String {
    match torchsnap_gadget_ui::encode_inline(inline, |message| data::encode(message)) {
        Ok(tree) => pretty(&tree),
        Err(error) => format!("<not encodable: {error}>"),
    }
}

/// The JSON of a tree, indented.
fn pretty(tree: &torchsnap_gadget_ui::wire::TreeJson) -> String {
    let value: serde_json::Value =
        serde_json::from_str(tree.as_str()).expect("the SDK writes valid JSON");
    serde_json::to_string_pretty(&value).expect("a JSON value writes") + "\n"
}

/// Every text and markdown source of `tree`, in tree order: what a reader
/// of the view sees, line by line.
pub fn texts<A>(tree: &Primitive<A>) -> Vec<String> {
    let mut texts = Vec::new();
    tree.walk(&mut |node| match node {
        Primitive::Text(text) => texts.push(text.text.as_str().to_owned()),
        Primitive::Markdown(markdown) => texts.push(markdown.source.as_str().to_owned()),
        _ => {}
    });
    texts
}

/// The label and value of each fact of a stats tree as `StatsReply`
/// writes it, read as the host checks a stats tree: the texts of the
/// facts are all the labels, then all the values, in the order of the
/// facts.
pub fn facts_of(
    tree: &torchsnap_gadget_ui::wire::TreeJson,
) -> Result<Vec<(String, String)>, Refusal> {
    let tree = Primitive::<String>::from_wire(tree, Root::Stats, &Caps::HOST)?;
    let texts = texts(&tree);
    let (labels, values) = texts.split_at(texts.len() / 2);
    Ok(labels.iter().cloned().zip(values.iter().cloned()).collect())
}
