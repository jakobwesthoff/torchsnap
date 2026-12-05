// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model crate's wire table and the WIT `tree` record, one into the
//! other. The two have the same shape; the WIT types are generated, so
//! the model crate cannot name them.

use torchsnap_gadget_ui::wire::WireTree;

use crate::effects::encode_prop;
use crate::torchsnap::gadget::tree as wit_tree;

/// The table as the record the host lifts.
pub(crate) fn to_wit(tree: WireTree) -> wit_tree::Tree {
    wit_tree::Tree {
        root: tree.root,
        nodes: tree
            .nodes
            .into_iter()
            .map(|node| wit_tree::Node {
                kind: node.kind,
                key: node.key,
                props: node.props.into_iter().map(encode_prop).collect(),
                children: node.children,
            })
            .collect(),
        props: tree.props.into_iter().map(encode_prop).collect(),
    }
}

#[cfg(any(test, feature = "testing"))]
fn decode_value(value: &wit_tree::Value) -> torchsnap_gadget_ui::Value {
    use torchsnap_gadget_ui::Value;
    match value {
        wit_tree::Value::Text(v) => Value::Text(v.clone()),
        wit_tree::Value::Int(v) => Value::Int(*v),
        wit_tree::Value::Float(v) => Value::Float(*v),
        wit_tree::Value::Flag(v) => Value::Flag(*v),
        wit_tree::Value::Nodes(v) => Value::Nodes(v.clone()),
        wit_tree::Value::Texts(v) => Value::Texts(v.clone()),
        wit_tree::Value::Ints(v) => Value::Ints(v.clone()),
        wit_tree::Value::Floats(v) => Value::Floats(v.clone()),
        wit_tree::Value::Data(v) => Value::Data(v.clone()),
    }
}

/// The record as the table the host validates, for tests that read what a
/// gadget sent.
#[cfg(any(test, feature = "testing"))]
pub(crate) fn from_wit(tree: &wit_tree::Tree) -> WireTree {
    use torchsnap_gadget_ui::Prop;
    use torchsnap_gadget_ui::wire::WireNode;
    let props = |props: &[wit_tree::Prop]| -> Vec<Prop> {
        props
            .iter()
            .map(|prop| Prop::new(prop.name.clone(), decode_value(&prop.value)))
            .collect()
    };
    WireTree {
        root: tree.root,
        nodes: tree
            .nodes
            .iter()
            .map(|node| WireNode {
                kind: node.kind.clone(),
                key: node.key.clone(),
                props: props(&node.props),
                children: node.children.clone(),
            })
            .collect(),
        props: props(&tree.props),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_gadget_ui::wire::WireNode;
    use torchsnap_gadget_ui::{Prop, Value};

    #[test]
    fn a_table_survives_the_trip_through_the_wit_record() {
        let table = WireTree {
            root: 0,
            nodes: vec![
                WireNode {
                    kind: "ts.stack".into(),
                    key: Some("k".into()),
                    props: vec![
                        Prop::new("a", Value::Text("x".into())),
                        Prop::new("b", Value::Int(-3)),
                        Prop::new("c", Value::Float(0.5)),
                        Prop::new("d", Value::Flag(true)),
                        Prop::new("e", Value::Nodes(vec![1])),
                        Prop::new("f", Value::Texts(vec!["t".into()])),
                        Prop::new("g", Value::Ints(vec![1, 2])),
                        Prop::new("h", Value::Floats(vec![1.5])),
                        Prop::new("i", Value::Data(vec![9])),
                    ],
                    children: vec![1],
                },
                WireNode {
                    kind: "ts.divider".into(),
                    key: None,
                    props: vec![],
                    children: vec![],
                },
            ],
            props: vec![Prop::new("level", Value::Int(1))],
        };
        assert_eq!(from_wit(&to_wit(table.clone())), table);
    }
}
