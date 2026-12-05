// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A query answer as the host takes it: encoded as the SDK sends it and
//! checked by the validator the host runs, with the host's caps.

use serde::Serialize;
use torchsnap_gadget_ui::QueryResponse;
use torchsnap_gadget_ui::ui::{self, FactValue};
use torchsnap_gadget_ui_host::ValidateInline as _;
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::{
    Caps, Checked, Diagnostic, Refusal, RefusalKind, ValidInline, ValidKind, ValidNode,
    ValidResults,
};
use torchsnap_ui_kit::Icon;

use crate::data;

/// What the host makes of a query answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Validated {
    /// The rows; `None` when the answer takes no part in the list.
    pub rows: Option<ValidResults<Icon>>,
    /// The inline view, if the answer offers one.
    pub inline: Option<ValidInline<Icon>>,
    /// The repairs the validator made to both trees, such as a cut text or
    /// a dropped highlight. The host shows the repaired trees and writes
    /// these to the gadget's console. The validator keeps the first 16 of
    /// each tree.
    pub diagnostics: Vec<Diagnostic>,
    /// How many further repairs the validator counted but did not keep.
    pub omitted: usize,
}

/// Check `response` as the host does after the gadget's `query`: the
/// rows tree and the inline view, each with [`Caps::HOST`]. A refused
/// tree is the host's refusal, with the rule it broke; the host then shows
/// none of that tree.
pub fn validate<M: Serialize>(response: &QueryResponse<M>) -> Result<Validated, Refusal> {
    let trees = checked_trees(response)?;
    let mut diagnostics = Vec::new();
    let mut omitted = 0;
    let rows = trees.rows.map(|checked| {
        diagnostics.extend(checked.diagnostics);
        omitted += checked.omitted;
        checked.value
    });
    let inline = trees.inline.map(|checked| {
        diagnostics.extend(checked.diagnostics);
        omitted += checked.omitted;
        checked.value
    });
    Ok(Validated {
        rows,
        inline,
        diagnostics,
        omitted,
    })
}

/// Both trees of a query answer as the validator checked them, each with
/// its own repairs: the host names the tree a repair belongs to.
pub(super) struct CheckedTrees {
    pub rows: Option<Checked<ValidResults<Icon>>>,
    pub inline: Option<Checked<ValidInline<Icon>>>,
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
        Some(inline) => Some(inline.validate_with(|message| data::encode(message))?),
    };
    Ok(CheckedTrees { rows, inline })
}

/// The inline view as the JSON the host receives, indented: every node
/// with its properties, the actions' messages as the JSON the SDK sends.
/// For snapshot tests of a gadget's view.
pub fn dump<M: Serialize>(inline: &ui::ScoredInline<M>) -> String {
    match inline.encode_with(|message| data::encode(message)) {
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

/// Every text of `content`, depth first, as the validator passed it: what
/// a reader of the view sees, line by line.
pub fn content_text<I>(content: &ValidNode<I>) -> Vec<String> {
    let mut texts = Vec::new();
    collect_text(content, &mut texts);
    texts
}

fn collect_text<I>(node: &ValidNode<I>, texts: &mut Vec<String>) {
    match node.kind() {
        ValidKind::Stack { children, .. } => {
            for child in children {
                collect_text(child, texts);
            }
        }
        ValidKind::Group {
            title, children, ..
        } => {
            texts.push(title.clone());
            for child in children {
                collect_text(child, texts);
            }
        }
        ValidKind::Text { content, .. } => texts.push(content.clone()),
        ValidKind::Badge { label, .. } => texts.push(label.clone()),
        ValidKind::Progress { label, .. } => texts.push(label.clone()),
        ValidKind::Facts { facts, .. } => {
            for (label, value) in facts {
                texts.push(label.clone());
                if let FactValue::Text(value) = value {
                    texts.push(value.clone());
                }
            }
        }
        // Icons, times and layout nodes hold no text of the gadget's.
        _ => {}
    }
}
