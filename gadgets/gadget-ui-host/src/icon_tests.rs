// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of icon labels: an icon with a label is spoken by its label, an
//! icon without one is decorative, and an author's check warns for an
//! accessory icon a screen reader would skip.

use crate::ValidateView as _;
use crate::model::{DiagnosticKind, RefusalKind, ValidAccessory, ValidKind};
use crate::test_support::{json, refusal_of_view, valid_view, view_json};
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::ui::{self, Accessory};

type Msg = &'static str;

/// The tree a node is written as, as JSON values.
fn written(node: impl Into<ui::Node<Msg>>) -> serde_json::Value {
    serde_json::from_str(view_json(node).as_str()).expect("the SDK writes JSON")
}

fn pin() -> Icon {
    Icon::Emoji("📌".into())
}

/// The label of the icon a one-node view holds.
fn valid_label(icon: ui::IconBuilder) -> Option<String> {
    let view = valid_view(icon);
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
    let view = valid_view(list);
    view.value.collection().expect("a list").items()[0]
        .item()
        .expect("an item")
        .accessories()
        .to_vec()
}

#[test]
fn an_icon_node_carries_its_label_and_is_decorative_without_one() {
    let labelled = written(ui::icon(pin()).label("Pinned"));
    assert_eq!(labelled["kind"]["ts.icon"]["label"], "Pinned");
    assert_eq!(
        valid_label(ui::icon(pin()).label("Pinned")),
        Some("Pinned".into())
    );

    let bare = written(ui::icon(pin()));
    assert!(bare["kind"]["ts.icon"].get("label").is_none());
    assert_eq!(valid_label(ui::icon(pin())), None);
}

#[test]
fn a_label_is_one_line_and_a_blank_one_leaves_the_icon_decorative() {
    let label = valid_label(ui::icon(pin()).label("Pinned\nnote")).expect("a label");
    assert!(!label.contains('\n'), "{label:?}");
    assert_eq!(valid_label(ui::icon(pin()).label(" \u{200b} ")), None);
}

#[test]
fn an_accessory_icon_carries_its_label_into_the_tree_and_through_the_validator() {
    let list = ui::list::<Msg>("Notes")
        .item(ui::item("a", "A").accessory(Accessory::labelled_icon(pin(), "Pinned")));
    let accessory = &written(list)["kind"]["ts.collection"]["items"][0]["accessories"][0];
    assert_eq!(accessory["icon"]["label"], "Pinned");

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

    let host = valid_view(unlabelled.clone());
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
fn a_label_of_the_wrong_type_refuses_with_the_field_named() {
    let tree = json(r#"{"kind":{"ts.icon":{"icon":{"emoji":"x"},"label":3}}}"#);
    let refusal = refusal_of_view(&tree);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.starts_with("view.kind.ts.icon.label: "),
        "{}",
        refusal.detail
    );
}
