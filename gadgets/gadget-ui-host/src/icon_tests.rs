// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of icon labels: an icon with a label is spoken by its label, an
//! icon without one is decorative, and an author's check warns for an
//! accessory icon a screen reader would skip.

use crate::ValidateView as _;
use crate::model;
use crate::model::{Caps, DiagnosticKind, ValidAccessory, ValidKind};
use torchsnap_gadget_ui::ui::{self, Accessory};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Icon, Prop, Value};

type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes")
}

fn pin() -> Icon {
    Icon::Emoji("📌".into())
}

fn label_of(node: &WireNode) -> Option<&Value> {
    node.props
        .iter()
        .find(|prop| prop.name == "label")
        .map(|prop| &prop.value)
}

/// The label of the icon a one-node view holds.
fn valid_label(icon: ui::IconBuilder) -> Option<String> {
    let view = model::validate_view(&encode(icon), &Caps::HOST).expect("valid");
    let [node] = view.value.header() else {
        panic!("one node");
    };
    let ValidKind::Icon { label, .. } = node.kind() else {
        panic!("an icon: {node:?}");
    };
    label.clone()
}

/// The accessories of the only item of a list.
fn accessories_of(accessory: Accessory) -> Vec<ValidAccessory<Icon>> {
    let list = ui::list::<Msg>("Notes").item(ui::item("a", "A").accessory(accessory));
    let view = model::validate_view(&encode(list), &Caps::HOST).expect("valid");
    view.value.collection().expect("a list").items()[0]
        .item()
        .expect("an item")
        .accessories()
        .to_vec()
}

#[test]
fn an_icon_node_carries_its_label_and_is_decorative_without_one() {
    let wire = encode(ui::icon(pin()).label("Pinned"));
    assert_eq!(
        label_of(&wire.nodes[0]),
        Some(&Value::Text("Pinned".into()))
    );
    assert_eq!(
        valid_label(ui::icon(pin()).label("Pinned")),
        Some("Pinned".into())
    );

    let wire = encode(ui::icon(pin()));
    assert_eq!(label_of(&wire.nodes[0]), None);
    assert_eq!(valid_label(ui::icon(pin())), None);
}

#[test]
fn a_label_is_one_line_and_a_blank_one_leaves_the_icon_decorative() {
    let label = valid_label(ui::icon(pin()).label("Pinned\nnote")).expect("a label");
    assert!(!label.contains('\n'), "{label:?}");
    assert_eq!(valid_label(ui::icon(pin()).label(" \u{200b} ")), None);
}

#[test]
fn an_accessory_icon_carries_its_label_onto_the_wire_and_through_the_validator() {
    let list = ui::list::<Msg>("Notes")
        .item(ui::item("a", "A").accessory(Accessory::labelled_icon(pin(), "Pinned")));
    let wire = encode(list);
    let leaf = wire
        .nodes
        .iter()
        .find(|node| node.kind == "ts.icon")
        .expect("the accessory's leaf");
    assert_eq!(label_of(leaf), Some(&Value::Text("Pinned".into())));

    assert_eq!(
        accessories_of(Accessory::labelled_icon(pin(), "Pinned")),
        [ValidAccessory::Icon {
            icon: Some(pin()),
            label: Some("Pinned".into()),
        }]
    );
    assert_eq!(
        accessories_of(Accessory::icon(pin())),
        [ValidAccessory::Icon {
            icon: Some(pin()),
            label: None,
        }]
    );
}

#[test]
fn the_author_s_check_warns_for_an_unlabelled_accessory_icon_and_the_host_does_not() {
    let unlabelled: ui::Node<Msg> = ui::list("Notes")
        .item(ui::item("a", "A").accessory(Accessory::icon(pin())))
        .item(ui::item("b", "B").accessory(Accessory::icon(pin())))
        .into();
    let checked = unlabelled
        .validate_view_with(|message| Ok(message.to_string()))
        .expect("valid");
    let warned: Vec<_> = checked
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.kind == DiagnosticKind::UnlabelledIcon)
        .collect();
    assert_eq!(warned.len(), 1, "one warning for the tree: {warned:?}");
    assert!(warned[0].detail.contains('2'), "{}", warned[0].detail);

    let host = model::validate_view(&encode(unlabelled.clone()), &Caps::HOST).expect("valid");
    assert!(
        host.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.kind != DiagnosticKind::UnlabelledIcon),
        "the host says nothing about it"
    );

    let labelled: ui::Node<Msg> = ui::list("Notes")
        .item(ui::item("a", "A").accessory(Accessory::labelled_icon(pin(), "Pinned")))
        .into();
    let checked = labelled
        .validate_view_with(|message| Ok(message.to_string()))
        .expect("valid");
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn a_raw_label_prop_of_the_wrong_type_is_ignored() {
    let mut wire = encode(ui::icon(pin()));
    let root = 0usize;
    wire.nodes[root].props.push(Prop {
        name: "label".into(),
        value: Value::Int(3),
    });
    let view = model::validate_view(&wire, &Caps::HOST).expect("valid");
    assert!(
        view.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::WrongPropertyType)
    );
}
