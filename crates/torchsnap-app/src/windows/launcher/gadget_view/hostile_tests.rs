// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The trees of the `hostile-ui-gadget` fixture that the host accepts,
//! drawn on the GPUI test platform: none of them panics the renderer, and
//! the caps the host holds them to keep the drawn view finite. The wire
//! trees are the fixture's (`crates/torchsnap-gadget-runtime/tests/fixtures/
//! hostile-ui-gadget`), written here again since the fixture is a wasm
//! crate; the tests of the host that load it are `hostile_tests` in
//! `torchsnap-core`.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{IntoElement, TestAppContext};
use torchsnap_gadget_ui::limits::{LIST_ITEMS, TREE_NODES};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Prop, Value};
use torchsnap_gadget_ui_host::model::{Caps, ValidView, validate_view};
use torchsnap_ui::controls::time_label::SystemClock;

use super::*;

fn text(name: &str, value: &str) -> Prop {
    Prop::new(name, Value::Text(value.to_owned()))
}

fn node(kind: &str, key: Option<&str>, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.to_owned(),
        key: key.map(str::to_owned),
        props,
        children,
    }
}

fn tree(nodes: Vec<WireNode>) -> WireTree {
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

/// A stack of stacks of text with `total` nodes, none holding over 200.
fn many_nodes(total: usize) -> WireTree {
    let below_root = total - 1;
    let mut groups = 1;
    while groups * 200 + groups < below_root {
        groups += 1;
    }
    let leaves = below_root - groups;
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); groups];
    for leaf in 0..leaves {
        members[leaf % groups].push((1 + groups + leaf) as u32);
    }
    let mut nodes = vec![node(
        "ts.stack",
        None,
        Vec::new(),
        (1..=groups as u32).collect(),
    )];
    nodes.extend(
        members
            .into_iter()
            .map(|group| node("ts.stack", None, Vec::new(), group)),
    );
    nodes.extend((0..leaves).map(|_| node("ts.text", None, vec![text("text", "x")], Vec::new())));
    tree(nodes)
}

fn collection_of(count: usize, key: impl Fn(usize) -> String) -> WireTree {
    let mut nodes = vec![node(
        "ts.collection",
        None,
        vec![text("label", "Items")],
        (1..=count as u32).collect(),
    )];
    nodes.extend((0..count).map(|index| {
        node(
            "ts.item",
            Some(&key(index)),
            vec![text("title", "Item")],
            Vec::new(),
        )
    }));
    tree(nodes)
}

/// The tree as the host's validator passes it.
fn accepted(wire: &WireTree) -> ValidView<String> {
    validate_view(wire, &Caps::HOST)
        .expect("the host takes the tree")
        .value
        .map_icons(&mut |_| None)
}

/// How many items the host kept of the collection of `view`.
fn kept_items(view: &ValidView<String>) -> usize {
    view.collection()
        .expect("a collection")
        .items()
        .iter()
        .filter_map(|slot| slot.item())
        .count()
}

/// `view` drawn in a test window; the height it took.
fn drawn(cx: &mut TestAppContext, view: ValidView<String>) -> f32 {
    cx.update(torchsnap_ui::theme::init);
    let view = Arc::new(view);
    torchsnap_ui::test_support::laid_out_height(cx, move || {
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            600.0,
        )
        .into_any_element()
    })
}

#[gpui::test]
fn a_tree_of_the_most_nodes_is_drawn_without_a_panic(cx: &mut TestAppContext) {
    let view = accepted(&many_nodes(TREE_NODES));

    let height = drawn(cx, view);

    assert!(height > 0.0, "{height}");
}

#[gpui::test]
fn a_collection_of_the_most_items_is_drawn_whole_in_its_spacers(cx: &mut TestAppContext) {
    let view = accepted(&collection_of(LIST_ITEMS, |index| format!("item-{index}")));
    assert_eq!(kept_items(&view), LIST_ITEMS);
    let one = accepted(&collection_of(1, |index| format!("item-{index}")));

    let height = drawn(cx, view);
    let one_height = drawn(cx, one);

    // The spacers stand for the rows that are not drawn: the list is as
    // high as its rows would be, not as high as the rows on screen.
    assert!(
        height > one_height * (LIST_ITEMS as f32) / 2.0,
        "{height} for {LIST_ITEMS} items, {one_height} for one"
    );
}

#[gpui::test]
fn a_collection_cut_at_the_cap_is_drawn(cx: &mut TestAppContext) {
    let over = accepted(&collection_of(LIST_ITEMS + 1, |index| {
        format!("item-{index}")
    }));
    assert_eq!(kept_items(&over), LIST_ITEMS, "the next item is cut");
    let at = accepted(&collection_of(LIST_ITEMS, |index| format!("item-{index}")));

    let over_height = drawn(cx, over);
    let at_height = drawn(cx, at);

    assert_eq!(
        over_height, at_height,
        "the cut list is the list at the cap"
    );
}

// The validator keeps the place of an item it dropped as an inert slot,
// which the surface draws as a placeholder the height of a row, so the
// items after it stay where the gadget put them.
#[gpui::test]
fn two_items_with_one_key_are_drawn_as_one_item_and_one_placeholder(cx: &mut TestAppContext) {
    let view = accepted(&collection_of(2, |_| "same".to_owned()));
    assert_eq!(kept_items(&view), 1, "the second item is dropped");
    assert_eq!(
        view.collection().expect("a collection").items().len(),
        2,
        "and its place is kept"
    );
    let two = accepted(&collection_of(2, |index| format!("item-{index}")));

    let height = drawn(cx, view);
    let two_height = drawn(cx, two);

    assert_eq!(height, two_height, "the placeholder is as high as a row");
}

#[gpui::test]
fn text_with_bidirectional_controls_is_announced_and_drawn_without_them(cx: &mut TestAppContext) {
    let hostile = "a\u{202e}b\u{2066}c\u{200f}d\u{061c}e\u{200b}f\u{e0041}g";
    let wire = tree(vec![
        node("ts.stack", None, Vec::new(), vec![1]),
        node("ts.text", None, vec![text("text", hostile)], Vec::new()),
    ]);
    let view = accepted(&wire);

    let spoken = announced_text(&view).expect("the text is announced");
    for control in [
        '\u{202e}',
        '\u{2066}',
        '\u{200f}',
        '\u{061c}',
        '\u{200b}',
        '\u{e0041}',
    ] {
        assert!(
            !spoken.contains(control),
            "U+{:04X} in {spoken:?}",
            control as u32
        );
    }
    assert_eq!(spoken, "abcdefg");
    assert!(drawn(cx, view) > 0.0);
}
