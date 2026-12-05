// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use crate::Primitive;

fn tree(value: serde_json::Value) -> Primitive<String> {
    serde_json::from_value(value).expect("a test tree decodes")
}

#[test]
fn a_leaf_is_one_node() {
    assert_eq!(tree(json!({ "text": { "text": "a" } })).node_count(), 1);
}

#[test]
fn every_child_row_and_placeholder_counts() {
    let tree = tree(json!({ "div": { "children": [
        { "actionable": { "key": "a", "label": "a",
            "child": { "text": { "text": "a" } } } },
        { "virtual_list": { "key": "rows", "row_height": 20.0, "total": 2,
            "rows": [{ "text": { "text": "1" } }, { "text": { "text": "2" } }],
            "placeholder": { "text": { "text": "" } } } }
    ] } }));
    // div, actionable and its text, the list, two rows, the placeholder.
    assert_eq!(tree.node_count(), 7);
}

#[test]
fn a_walk_visits_every_node_in_tree_order() {
    let tree = tree(json!({ "div": { "children": [
        { "text": { "text": "a" } },
        { "actionable": { "key": "b", "label": "b",
            "child": { "text": { "text": "b" } } } }
    ] } }));
    let mut kinds = Vec::new();
    tree.walk(&mut |node| kinds.push(node.kind()));
    use crate::PrimitiveKind as Kind;
    assert_eq!(kinds, [Kind::Div, Kind::Text, Kind::Actionable, Kind::Text]);
}
