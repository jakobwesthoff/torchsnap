// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A query answer as the host takes it: encoded as the SDK sends it and
//! checked as the host checks it, with the host's caps.

use serde::Serialize;
use torchsnap_gadget_ui::QueryResponse;
use torchsnap_gadget_ui::ui::{InlineTree, Primitive};
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::{
    Caps, Checked, Diagnostic, Refusal, RefusalKind, ValidResults,
};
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
    /// The repairs the check made to the rows, such as a cut text or a
    /// dropped highlight. The host shows the repaired rows and writes these
    /// to the gadget's console. The check keeps the first 16. An inline
    /// view is never repaired: a broken one is refused.
    pub diagnostics: Vec<Diagnostic>,
    /// How many further repairs the check counted but did not keep.
    pub omitted: usize,
}

/// Check `response` as the host does after the gadget's `query`: the
/// rows tree and the inline view, each with [`Caps::HOST`]. A refused
/// tree is the host's refusal, with the rule it broke; the host then shows
/// none of that tree.
pub fn validate<M: Serialize>(response: &QueryResponse<M>) -> Result<Validated, Refusal> {
    let trees = checked_trees(response)?;
    let (rows, diagnostics, omitted) = match trees.rows {
        Some(checked) => (Some(checked.value), checked.diagnostics, checked.omitted),
        None => (None, Vec::new(), 0),
    };
    Ok(Validated {
        rows,
        inline: trees.inline,
        diagnostics,
        omitted,
    })
}

/// Both trees of a query answer as the host checked them: the rows with
/// their repairs, and the inline view.
pub(super) struct CheckedTrees {
    pub rows: Option<Checked<ValidResults<Icon>>>,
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
            Some(model::validate_results(&encoded.tree, &Caps::HOST)?)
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
            Some(InlineTree::from_wire(&tree, Root::Inline, &Caps::HOST)?)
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
/// writes it, read as the host checks a stats tree: one fact a row, label
/// then value.
pub fn facts_of(
    tree: &torchsnap_gadget_ui::wire::TreeJson,
) -> Result<Vec<(String, String)>, Refusal> {
    let tree = Primitive::<String>::from_wire(tree, Root::Stats, &Caps::HOST)?;
    Ok(texts(&tree)
        .chunks(2)
        .map(|pair| (pair[0].clone(), pair.get(1).cloned().unwrap_or_default()))
        .collect())
}
