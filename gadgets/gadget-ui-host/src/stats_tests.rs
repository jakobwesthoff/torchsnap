// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tree a settings page `stats` item is answered with: one `ts.facts`
//! node at the root and nothing else.

use crate::model::{self, Caps, DiagnosticKind, RefusalKind};
use torchsnap_gadget_ui::ui::FactValue;
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Prop, Value};

fn node(kind: &str, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.into(),
        key: None,
        props,
        children,
    }
}

fn facts(count: usize) -> WireNode {
    node(
        "ts.facts",
        vec![
            Prop::new(
                "labels",
                Value::Texts((0..count).map(|n| format!("label {n}")).collect()),
            ),
            Prop::new(
                "values",
                Value::Texts((0..count).map(|n| format!("value {n}")).collect()),
            ),
        ],
        vec![],
    )
}

fn tree(nodes: Vec<WireNode>) -> WireTree {
    WireTree {
        nodes,
        props: vec![],
    }
}

#[test]
fn a_facts_root_gives_its_rows_in_order() {
    let checked = model::validate_stats(&tree(vec![facts(2)]), &Caps::HOST).expect("a valid tree");
    assert_eq!(
        checked.value,
        [
            ("label 0".to_owned(), FactValue::Text("value 0".into())),
            ("label 1".to_owned(), FactValue::Text("value 1".into())),
        ]
    );
    assert!(checked.diagnostics.is_empty());
}

#[test]
fn a_stats_tree_with_another_root_is_refused() {
    for root in [
        node(
            "ts.text",
            vec![Prop::new("text", Value::Text("x".into()))],
            vec![],
        ),
        node("ts.stack", vec![], vec![]),
    ] {
        let wire = tree(vec![root]);
        let refusal = model::validate_stats(&wire, &Caps::HOST).expect_err("not a facts root");
        assert_eq!(refusal.kind, RefusalKind::WrongRoot);
    }
}

#[test]
fn a_node_beside_the_facts_is_refused() {
    let wire = tree(vec![facts(1), facts(1)]);
    let refusal = model::validate_stats(&wire, &Caps::HOST).expect_err("a second node");
    assert_eq!(refusal.kind, RefusalKind::Orphan);
}

#[test]
fn a_table_without_nodes_is_refused() {
    let refusal = model::validate_stats(&tree(vec![]), &Caps::HOST).expect_err("no root");
    assert_eq!(refusal.kind, RefusalKind::EmptyTable);
}

#[test]
fn facts_over_the_cap_are_cut_and_reported() {
    let over = Caps::HOST.facts + 1;
    let checked = model::validate_stats(&tree(vec![facts(over)]), &Caps::HOST).expect("valid");
    assert_eq!(checked.value.len(), Caps::HOST.facts);
    let kinds: Vec<_> = checked.diagnostics.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::FactsCut]);
}
