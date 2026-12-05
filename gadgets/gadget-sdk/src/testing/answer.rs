// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A search answer as the host takes it: encoded as the SDK sends it and
//! checked by the validator the host runs, with the host's caps.

use serde::Serialize;
use torchsnap_gadget_ui::ui::{
    self, Caps, Diagnostic, FactValue, Refusal, RefusalKind, ValidInline, ValidKind, ValidNode,
    ValidResults,
};
use torchsnap_gadget_ui::{Icon, SearchResponse};

use crate::data;

/// What the host makes of a search answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Validated {
    /// The rows; `None` when the answer takes no part in the list.
    pub rows: Option<ValidResults<Icon>>,
    /// The inline view, if the answer offers one.
    pub inline: Option<ValidInline<Icon>>,
    /// The repairs the validator made to both trees, such as a cut text or
    /// a dropped highlight. The host shows the repaired trees and writes
    /// these to the gadget's console.
    pub diagnostics: Vec<Diagnostic>,
}

/// Check `response` as the host does after the gadget's `search`: the
/// rows tree and the inline view, each with [`Caps::HOST`]. A refused
/// tree is the host's refusal, with the rule it broke; the host then shows
/// none of that tree.
pub fn validate<M: Serialize>(response: &SearchResponse<M>) -> Result<Validated, Refusal> {
    let mut diagnostics = Vec::new();
    let rows = match &response.results {
        None => None,
        Some(rows) => {
            let encoded = ui::encode_results(rows, |message| data::encode(message));
            if let Some(dropped) = encoded.dropped.first() {
                return Err(Refusal {
                    kind: RefusalKind::ActionNotEncodable,
                    detail: format!("the row `{}`: {}", dropped.key, dropped.error),
                });
            }
            let checked = ui::validate_results(&encoded.tree, &Caps::HOST)?;
            diagnostics.extend(checked.diagnostics);
            Some(checked.value)
        }
    };
    let inline = match &response.inline {
        None => None,
        Some(inline) => {
            let checked = inline.validate_with(|message| data::encode(message))?;
            diagnostics.extend(checked.diagnostics);
            Some(checked.value)
        }
    };
    Ok(Validated {
        rows,
        inline,
        diagnostics,
    })
}

/// The inline view as indented text, as the host receives it: one line
/// per node with its properties, the actions' messages as the JSON the
/// SDK sends. For snapshot tests of a gadget's view.
pub fn dump<M: Serialize>(inline: &ui::ScoredInline<M>) -> String {
    match inline.encode_with(|message| data::encode(message)) {
        Ok(tree) => ui::dump(&tree),
        Err(error) => format!("<not encodable: {error}>"),
    }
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
