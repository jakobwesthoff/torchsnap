// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_ui::wire::WireNode;
use torchsnap_gadget_ui::{Prop, Value};

#[test]
fn a_table_survives_the_trip_through_the_wit_record() {
    let table = WireTree {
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
