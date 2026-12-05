// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the node count the host caps a tree by: each kind that holds
//! other nodes counts them, and the rows of a collection count wherever
//! the collection stands.

use crate::Never;
use crate::ui::{self, Accessory, Node, Share};

/// A stack of two texts: three nodes.
fn three() -> ui::Stack<Never> {
    ui::vstack().child(ui::text("a")).child(ui::text("b"))
}

/// A list of two rows, the first with one accessory: three nodes.
fn rows() -> ui::Collection<'static, Never, ui::Rows> {
    ui::list("L")
        .item(ui::item("a", "A").accessory(Accessory::text("t")))
        .item(ui::item("b", "B"))
}

#[test]
fn a_group_counts_itself_and_its_children() {
    let node: Node<Never> = ui::group("G").child(three()).child(ui::text("c")).into();
    assert_eq!(node.wire_nodes(), 1 + 3 + 1);
}

#[test]
fn a_split_counts_both_panes() {
    let node: Node<Never> = ui::split(Share::Half, three(), ui::text("c")).into();
    assert_eq!(node.wire_nodes(), 1 + 3 + 1);
}

#[test]
fn a_detail_counts_its_content_and_a_scroll_its_child() {
    let detail: Node<Never> = ui::detail("k", three()).into();
    assert_eq!(detail.wire_nodes(), 1 + 3);
    let scroll: Node<Never> = ui::scroll("s", three()).into();
    assert_eq!(scroll.wire_nodes(), 1 + 3);
}

#[test]
fn a_detail_without_content_counts_itself() {
    let node: Node<Never> = ui::with_detail(rows(), None).into();
    // the split, the list with its three nodes and the empty detail
    assert_eq!(node.wire_nodes(), 1 + (1 + 3) + 1);
}

#[test]
fn an_inline_counts_itself_and_its_content() {
    let text: Node<Never> = ui::inline("k", "t", ui::text("x")).into();
    assert_eq!(text.wire_nodes(), 1 + 1);
    let stack: Node<Never> = ui::inline("k", "t", three()).into();
    assert_eq!(stack.wire_nodes(), 1 + 3);
}

#[test]
fn rows_count_wherever_their_collection_stands() {
    let in_group: Node<Never> = ui::group("G").child(rows()).into();
    assert_eq!(in_group.item_wire_nodes(), 3);

    let in_detail: Node<Never> = ui::detail("k", rows()).into();
    assert_eq!(in_detail.item_wire_nodes(), 3);

    let in_scroll: Node<Never> = ui::scroll("s", rows()).into();
    assert_eq!(in_scroll.item_wire_nodes(), 3);

    let in_stack: Node<Never> = ui::vstack().child(ui::text("a")).child(rows()).into();
    assert_eq!(in_stack.item_wire_nodes(), 3);
}

#[test]
fn the_rows_of_both_split_panes_add_up() {
    let node: Node<Never> = ui::split(Share::Half, rows(), rows()).into();
    assert_eq!(node.item_wire_nodes(), 6);
}

#[test]
fn a_tree_without_a_collection_has_no_rows() {
    let node: Node<Never> = three().into();
    assert_eq!(node.item_wire_nodes(), 0);
}
