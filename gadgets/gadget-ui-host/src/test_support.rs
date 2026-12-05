// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the tests of this crate share: a tree is built with the builders
//! and written as the SDK writes it, or written by hand as JSON when the
//! case is a tree no builder makes. Messages are `&str`, written as they
//! are.

use torchsnap_gadget_ui::model::{Node, ScoredInline, TreeJson, encode_results};

use torchsnap_gadget_ui::{Never, Scored};
use torchsnap_ui_kit::Icon;

use crate::model::{
    Caps, Checked, Refusal, ValidInline, ValidNode, ValidResults, ValidView, validate_content,
    validate_inline, validate_results, validate_stats, validate_view,
};

/// A tree written by hand.
pub(crate) fn json(text: impl Into<String>) -> TreeJson {
    TreeJson::from_json(text)
}

/// The view `node` as the host receives it.
pub(crate) fn view_json(node: impl Into<Node<&'static str>>) -> TreeJson {
    node.into()
        .encode_with(|message| Ok((*message).to_owned()))
        .expect("a `&str` message encodes")
}

/// The content `node` as the host receives it.
pub(crate) fn content_json(node: impl Into<Node<Never>>) -> TreeJson {
    node.into().encode()
}

/// What the host makes of a view built with the builders.
pub(crate) fn valid_view(node: impl Into<Node<&'static str>>) -> Checked<ValidView<Icon>> {
    let tree = view_json(node);
    validate_view(&tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("expected a view, got {refusal}"))
}

/// What the host makes of a view's text.
pub(crate) fn valid_view_of(tree: &TreeJson) -> Checked<ValidView<Icon>> {
    validate_view(tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("expected a view, got {refusal}"))
}

/// What the host makes of a content tree built with the builders.
pub(crate) fn valid_content(node: impl Into<Node<Never>>) -> Checked<ValidNode<Icon>> {
    let tree = content_json(node);
    validate_content(&tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("expected a content tree, got {refusal}"))
}

/// What the host makes of a content tree's text, which may be refused.
pub(crate) fn content_result(tree: &TreeJson) -> Result<Checked<ValidNode<Icon>>, Refusal> {
    validate_content(tree, &Caps::HOST)
}

/// What the host makes of a content tree's text.
pub(crate) fn valid_content_of(tree: &TreeJson) -> Checked<ValidNode<Icon>> {
    content_result(tree).unwrap_or_else(|refusal| panic!("expected a content tree, got {refusal}"))
}

/// The refusal a content tree's text gets.
pub(crate) fn refusal_of_content(tree: &TreeJson) -> Refusal {
    match content_result(tree) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal,
    }
}

/// The rule a content tree built with the builders broke.
pub(crate) fn content_refusal(node: impl Into<Node<Never>>) -> Refusal {
    refusal_of_content(&content_json(node))
}

/// The rule a view broke, for a tree built with the builders.
pub(crate) fn view_refusal(node: impl Into<Node<&'static str>>) -> Refusal {
    refusal_of_view(&view_json(node))
}

/// The refusal a view's text gets.
pub(crate) fn refusal_of_view(tree: &TreeJson) -> Refusal {
    match validate_view(tree, &Caps::HOST) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal,
    }
}

/// What the host makes of the rows of a search response.
pub(crate) fn valid_results(tree: &TreeJson) -> Checked<ValidResults<Icon>> {
    validate_results(tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("expected results, got {refusal}"))
}

/// What the host makes of an inline view's text.
pub(crate) fn valid_inline(tree: &TreeJson) -> Checked<ValidInline<Icon>> {
    validate_inline(tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("expected an inline view, got {refusal}"))
}

/// What the host makes of an inline view's text, which may be refused.
pub(crate) fn inline_result(tree: &TreeJson) -> Result<Checked<ValidInline<Icon>>, Refusal> {
    validate_inline(tree, &Caps::HOST)
}

/// The refusal an inline view's text gets.
pub(crate) fn refusal_of_inline(tree: &TreeJson) -> Refusal {
    match inline_result(tree) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal,
    }
}

/// The search response of an inline view built with the builders, as the
/// host receives it.
pub(crate) fn inline_json(inline: ScoredInline<&'static str>) -> TreeJson {
    inline
        .encode_with(|message| Ok((*message).to_owned()))
        .expect("a `&str` message encodes")
}

/// The refusal the text of an inline view built with the builders gets.
pub(crate) fn inline_refusal(inline: ScoredInline<&'static str>) -> Refusal {
    refusal_of_inline(&inline_json(inline))
}

/// The rows of a search response built with the builders, as the host
/// receives them.
pub(crate) fn results_json(rows: &[Scored<&'static str>]) -> TreeJson {
    let encoded = encode_results(rows, |message| Ok((*message).to_owned()));
    assert!(encoded.dropped.is_empty(), "{:?}", encoded.dropped);
    encoded.tree
}

/// The refusal the text of a search response gets.
pub(crate) fn refusal_of_results(tree: &TreeJson) -> Refusal {
    match validate_results(tree, &Caps::HOST) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal,
    }
}

/// What the host makes of the text of a settings page's `stats` answer.
pub(crate) fn valid_stats(
    tree: &TreeJson,
) -> Checked<Vec<(String, torchsnap_gadget_ui::model::FactValue)>> {
    validate_stats(tree, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("expected stats, got {refusal}"))
}

/// The refusal the text of a `stats` answer gets.
pub(crate) fn refusal_of_stats(tree: &TreeJson) -> Refusal {
    match validate_stats(tree, &Caps::HOST) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal,
    }
}
