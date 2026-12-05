// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the titled group and of stacks that stretch their children:
//! how they are built and encoded, and what the validator does with them.

use crate::ValidateContent as _;
use crate::model;
use crate::model::{Caps, DiagnosticKind, RefusalKind, ValidKind, ValidNode};
use torchsnap_gadget_ui::layout::{HOST, estimate_height};
use torchsnap_gadget_ui::ui::{self, Align, ImageRef};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Icon, Never, Prop, Value};

type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes")
}

fn ok(wire: &WireTree) -> model::Checked<model::ValidView<Icon>> {
    model::validate_view(wire, &Caps::HOST).unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn refusal(wire: &WireTree) -> RefusalKind {
    match model::validate_view(wire, &Caps::HOST) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal.kind,
    }
}

fn kinds<T>(checked: &model::Checked<T>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

fn list() -> ui::Collection<'static, Msg> {
    ui::list("History").item(ui::item("a", "First"))
}

/// The title and the children of a valid group.
fn group_of(node: &ValidNode<Icon>) -> (&str, &[ValidNode<Icon>]) {
    let ValidKind::Group { title, children } = node.kind() else {
        panic!("a group: {node:?}");
    };
    (title, children)
}

/// The children of a view's only node, a stack: a view without a
/// collection or an inline keeps its root as one display node.
fn stacked(view: &model::ValidView<Icon>) -> &[ValidNode<Icon>] {
    let [root] = view.header() else {
        panic!("one root: {:?}", view.header());
    };
    let ValidKind::Stack { children, .. } = root.kind() else {
        panic!("a stack: {root:?}");
    };
    children
}

fn wire_node(kind: &str, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.into(),
        key: None,
        props,
        children,
    }
}

fn text_prop(name: &str, value: &str) -> Prop {
    Prop {
        name: name.into(),
        value: Value::Text(value.into()),
    }
}

// --- the group ------------------------------------------------------------------

#[test]
fn a_group_encodes_its_title_and_its_children() {
    let wire = encode(
        ui::group("Totals")
            .key("totals")
            .child(ui::text("one"))
            .children([ui::text("two"), ui::text("three")]),
    );
    let root = &wire.nodes[0];
    assert_eq!(root.kind, "ts.group");
    assert_eq!(root.key.as_deref(), Some("totals"));
    assert_eq!(root.props, [text_prop("title", "Totals")]);
    assert_eq!(root.children.len(), 3);
}

#[test]
fn a_group_validates_with_its_cleaned_title_and_its_children() {
    let checked = ok(&encode(
        ui::vstack()
            .child(ui::group("Totals\ntoday").child(ui::text("one")))
            .child(list()),
    ));
    let [group] = checked.value.header() else {
        panic!("one header node: {:?}", checked.value.header());
    };
    let (title, children) = group_of(group);
    assert!(!title.contains('\n'), "a title is one line: {title:?}");
    assert!(title.starts_with("Totals"));
    assert_eq!(children.len(), 1);
}

#[test]
fn a_group_stands_in_a_detail() {
    let detail = ui::detail("a", ui::group("About").child(ui::text("y")));
    let view = ok(&encode(ui::with_detail(list(), Some(detail))));
    let model::ValidPane::Detail(detail) = view.value.split().expect("a split").second() else {
        panic!("a detail");
    };
    let content = detail.content().expect("the detail's tree");
    assert_eq!(group_of(content).0, "About");
}

#[test]
fn a_blank_title_refuses_the_tree() {
    let wire = encode(
        ui::vstack()
            .child(ui::group(" \u{200b} ").child(ui::text("x")))
            .child(list()),
    );
    assert_eq!(refusal(&wire), RefusalKind::MissingLabel);
}

#[test]
fn a_group_without_a_title_on_the_wire_is_dropped() {
    let wire = WireTree {
        nodes: vec![
            wire_node("ts.stack", vec![], vec![1, 3]),
            wire_node("ts.group", vec![], vec![2]),
            wire_node("ts.text", vec![text_prop("text", "x")], vec![]),
            wire_node("ts.text", vec![text_prop("text", "kept")], vec![]),
        ],
        props: Vec::new(),
    };
    let checked = ok(&wire);
    assert_eq!(kinds(&checked), [DiagnosticKind::MissingProperty]);
    let [kept] = stacked(&checked.value) else {
        panic!("the text after the group stays");
    };
    assert!(matches!(kept.kind(), ValidKind::Text { content, .. } if content == "kept"));
}

#[test]
fn an_empty_group_is_dropped_as_a_repair() {
    let empty = ok(&encode(
        ui::vstack()
            .child(ui::group::<Msg>("Nothing"))
            .child(ui::text("kept")),
    ));
    assert_eq!(kinds(&empty), [DiagnosticKind::EmptyGroup]);
    assert_eq!(stacked(&empty.value).len(), 1);

    // A group whose only child the validator drops is empty as well.
    let wire = WireTree {
        nodes: vec![
            wire_node("ts.stack", vec![], vec![1, 3]),
            wire_node("ts.group", vec![text_prop("title", "T")], vec![2]),
            wire_node("x.unknown", vec![], vec![]),
            wire_node("ts.text", vec![text_prop("text", "kept")], vec![]),
        ],
        props: Vec::new(),
    };
    let checked = ok(&wire);
    assert_eq!(
        kinds(&checked),
        [DiagnosticKind::UnknownKind, DiagnosticKind::EmptyGroup]
    );
    assert_eq!(stacked(&checked.value).len(), 1);
}

#[test]
fn a_group_holds_no_collection_inline_or_split() {
    let cases: Vec<(&str, ui::Node<Msg>)> = vec![
        ("a collection", ui::group("G").child(list()).into()),
        (
            "an inline",
            ui::vstack()
                .child(ui::group("G").child(ui::inline("i", "Inline", ui::text("x"))))
                .child(list())
                .into(),
        ),
        (
            "a split",
            ui::group("G").child(ui::with_detail(list(), None)).into(),
        ),
    ];
    for (case, node) in cases {
        assert_eq!(refusal(&encode(node)), RefusalKind::MisplacedKind, "{case}");
    }
}

#[test]
fn a_group_refuses_an_inline_view_until_the_inline_draws_it() {
    let inline = ui::inline("k", "Title", ui::group("G").child(ui::text("x")));
    let wire = inline
        .encode_with(|message: &Msg| Ok(message.to_string()))
        .expect("encodes");
    let refused = model::validate_inline(&wire, &Caps::HOST).expect_err("refused");
    assert_eq!(refused.kind, RefusalKind::LaterStep);
}

#[test]
fn a_group_counts_its_title_its_border_and_the_hairlines_between_its_rows() {
    let group: ui::Node<Msg> = ui::group("G")
        .child(ui::text("a"))
        .child(ui::text("b"))
        .into();
    let expected =
        HOST.group_title + 2.0 * HOST.group_border + 2.0 * HOST.text_body + HOST.group_hairline;
    assert_eq!(estimate_height(&group, &HOST), expected);
}

#[test]
fn an_image_in_a_group_is_one_of_the_tree_s_images() {
    let node: ui::Node<Msg> = ui::group("G")
        .child(ui::image(ImageRef::key("photo"), ui::Alt::decorative()))
        .into();
    let uses = ui::image_uses(&node);
    assert_eq!(uses.len(), 1);
}

// --- stretch --------------------------------------------------------------------

#[test]
fn a_stack_may_stretch_its_children_across_its_cross_axis() {
    let wire = encode(
        ui::vstack()
            .align(Align::Stretch)
            .child(ui::text("x"))
            .child(list()),
    );
    let root = &wire.nodes[0];
    assert!(root.props.contains(&text_prop("align", "stretch")));

    let content: ui::Node<Never> = ui::hstack()
        .align(Align::Stretch)
        .child(ui::text("x"))
        .into();
    let checked = content.validate().expect("valid");
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    assert!(matches!(
        checked.value.kind(),
        ValidKind::Stack {
            align: Align::Stretch,
            ..
        }
    ));
}
