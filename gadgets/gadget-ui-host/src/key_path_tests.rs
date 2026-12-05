// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of key paths: the identity the host keeps a node's state by (a
//! scroll offset, a code view's scroll, a markdown link's focus), made of
//! the keys of its keyed ancestors and its own key, so a sibling that
//! comes and goes does not reset it.

use crate::ValidateView as _;
use crate::model;
use crate::model::{Caps, DiagnosticKind, ValidKind, ValidNode, ValidPane};
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::wire::WireTree;

type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes")
}

fn view(node: impl Into<ui::Node<Msg>>) -> model::Checked<model::ValidView<Icon>> {
    model::validate_view(&encode(node), &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn list() -> ui::Collection<'static, Msg> {
    ui::list("History").item(ui::item("a", "First"))
}

/// Every node of a view's display parts and panes, depth first.
fn nodes(view: &model::ValidView<Icon>) -> Vec<&ValidNode<Icon>> {
    fn walk<'v>(node: &'v ValidNode<Icon>, out: &mut Vec<&'v ValidNode<Icon>>) {
        out.push(node);
        match node.kind() {
            ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
                children.iter().for_each(|child| walk(child, out));
            }
            ValidKind::Scroll { child } => walk(child, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for node in view
        .header()
        .iter()
        .chain(view.between())
        .chain(view.footer())
    {
        walk(node, &mut out);
    }
    if let Some(split) = view.split() {
        match split.second() {
            ValidPane::Detail(detail) => {
                if let Some(content) = detail.content() {
                    walk(content, &mut out);
                }
            }
            ValidPane::Content(node) => walk(node, &mut out),
        }
    }
    out
}

/// The key path of the only node of `kind_name` in the view.
fn key_path_of(view: &model::ValidView<Icon>, is: impl Fn(&ValidKind<Icon>) -> bool) -> String {
    let found: Vec<_> = nodes(view)
        .into_iter()
        .filter(|node| is(node.kind()))
        .collect();
    let [node] = found[..] else {
        panic!("one such node: {found:?}");
    };
    node.key_path().to_owned()
}

fn is_scroll(kind: &ValidKind<Icon>) -> bool {
    matches!(kind, ValidKind::Scroll { .. })
}

fn is_code(kind: &ValidKind<Icon>) -> bool {
    matches!(kind, ValidKind::Code { .. })
}

#[test]
fn a_key_path_holds_the_keys_of_keyed_ancestors_only() {
    let checked = view(
        ui::vstack()
            .child(
                ui::vstack()
                    .key("outer")
                    .child(ui::vstack().child(ui::scroll("notes", ui::text("x")))),
            )
            .child(list()),
    );
    assert_eq!(key_path_of(&checked.value, is_scroll), "/outer/notes");
}

#[test]
fn a_sibling_that_comes_and_goes_keeps_the_key_path() {
    let with = |shown: bool| {
        view(
            ui::vstack()
                .when(shown, |stack| stack.child(ui::text("new today")))
                .when(shown, |stack| stack.child(ui::badge("2").key("count")))
                // An unkeyed stack around the scroll, whose position the
                // positional path names.
                .child(ui::vstack().child(ui::scroll("notes", ui::text("x"))))
                .child(ui::code("let x = 1;")),
        )
    };
    let (shown, hidden) = (with(true), with(false));
    assert_eq!(
        key_path_of(&shown.value, is_scroll),
        key_path_of(&hidden.value, is_scroll)
    );
    let positional = |checked: &model::Checked<model::ValidView<Icon>>| {
        nodes(&checked.value)
            .into_iter()
            .find(|node| is_scroll(node.kind()))
            .expect("the scroll")
            .path()
            .to_owned()
    };
    assert_ne!(
        positional(&shown),
        positional(&hidden),
        "the positional path moves"
    );

    // An unkeyed node counts among its unkeyed siblings only, so the keyed
    // badge does not move it; the unkeyed text before it does.
    let keyed_only = |shown: bool| {
        view(
            ui::vstack()
                .when(shown, |stack| stack.child(ui::badge("2").key("count")))
                .child(ui::code("let x = 1;")),
        )
    };
    assert_eq!(
        key_path_of(&keyed_only(true).value, is_code),
        key_path_of(&keyed_only(false).value, is_code)
    );
}

#[test]
fn a_detail_s_nodes_have_key_paths_below_the_detail() {
    let detail = ui::detail("a", ui::vstack().child(ui::scroll("body", ui::text("y"))));
    let checked = view(ui::with_detail(list(), Some(detail)));
    let path = key_path_of(&checked.value, is_scroll);
    assert!(path.ends_with("/body"), "{path}");
}

#[test]
fn a_stateful_node_whose_key_path_is_taken_loses_its_state_identity() {
    let checked = view(
        ui::vstack()
            .child(ui::vstack().child(ui::scroll("notes", ui::text("a"))))
            .child(ui::vstack().child(ui::scroll("notes", ui::text("b"))))
            .child(list()),
    );
    let scrolls: Vec<_> = nodes(&checked.value)
        .into_iter()
        .filter(|node| is_scroll(node.kind()))
        .collect();
    assert_eq!(scrolls[0].state_key(), Some("/notes"));
    assert_eq!(scrolls[1].key_path(), "/notes");
    assert_eq!(scrolls[1].state_key(), None, "the later one has no state");
    assert!(
        checked
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::StateKeyTaken)
    );
}

#[test]
fn only_scrolls_code_and_markdown_keep_state() {
    let checked = view(ui::vstack().child(ui::text("x").key("t")).child(list()));
    let [text] = checked.value.header() else {
        panic!("one header node");
    };
    assert_eq!(text.key_path(), "/t");
    assert_eq!(text.state_key(), None);
}

#[test]
fn the_author_s_check_warns_for_unkeyed_state_after_a_keyless_sibling() {
    let warned = |node: ui::Node<Msg>| {
        node.validate_view_with(|message| Ok(message.to_string()))
            .expect("valid")
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::UnkeyedState)
    };
    assert!(warned(
        ui::vstack()
            .child(ui::text("x"))
            .child(ui::code("y"))
            .into()
    ));
    assert!(warned(
        ui::vstack()
            .child(ui::text("x"))
            .child(ui::markdown("[docs](https://example.com)"))
            .into()
    ));
    assert!(!warned(ui::vstack().child(ui::code("y")).into()));
    assert!(!warned(
        ui::vstack()
            .child(ui::text("x").key("t"))
            .child(ui::code("y"))
            .into()
    ));
    assert!(!warned(
        ui::vstack()
            .child(ui::text("x"))
            .child(ui::markdown("no links here"))
            .into()
    ));
    assert!(!warned(
        ui::vstack()
            .child(ui::text("x"))
            .child(ui::code("y").key("c"))
            .into()
    ));
}
