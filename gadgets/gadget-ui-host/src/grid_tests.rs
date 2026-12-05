// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the grid: its builder, the cells of its items on the wire and
//! what the validator accepts in a cell.

use crate::model;
use crate::model::{Caps, DiagnosticKind, RefusalKind, ValidKind};
use torchsnap_gadget_ui::geometry::{Aspect, CellSize, CollectionLayout, RowSize};
use torchsnap_gadget_ui::model::CollectionNode;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Icon, Prop, Value};

type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes")
}

fn prop<'a>(node: &'a WireNode, name: &str) -> Option<&'a Value> {
    node.props
        .iter()
        .find(|prop| prop.name == name)
        .map(|prop| &prop.value)
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn view(wire: &WireTree) -> model::Checked<model::ValidView<Icon>> {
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

fn emoji(key: &'static str, glyph: &str) -> ui::Item<Msg> {
    ui::item(key, key).cell(ui::Cell::icon(Icon::Emoji(glyph.into())))
}

#[test]
fn a_grid_writes_its_layout_cell_size_and_aspect() {
    let wire =
        encode(ui::grid("Emoji", CellSize::Medium, Aspect::Landscape).item(emoji("crab", "🦀")));
    let root = &wire.nodes[0];
    assert_eq!(prop(root, "layout"), Some(&text("grid")));
    assert_eq!(prop(root, "cell-size"), Some(&text("medium")));
    assert_eq!(prop(root, "aspect"), Some(&text("landscape")));
    assert_eq!(prop(root, "row-size"), None);

    let checked = view(&wire);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let collection = checked.value.collection().expect("a collection");
    assert_eq!(
        collection.layout(),
        CollectionLayout::Grid(CellSize::Medium, Aspect::Landscape)
    );
}

#[test]
fn a_list_lays_out_rows_of_its_size() {
    let wire = encode(ui::list::<Msg>("History").rows(RowSize::Double));
    let collection = view(&wire).value;
    assert_eq!(
        collection.collection().expect("a collection").layout(),
        CollectionLayout::Rows(RowSize::Double)
    );
}

#[test]
fn a_cell_is_a_subtree_after_its_item() {
    let wire = encode(ui::grid("Emoji", CellSize::Small, Aspect::Square).item(emoji("crab", "🦀")));
    let kinds: Vec<&str> = wire.nodes.iter().map(|node| node.kind.as_str()).collect();
    assert_eq!(kinds, ["ts.collection", "ts.item", "ts.icon"]);
    assert_eq!(prop(&wire.nodes[1], "cell"), Some(&Value::Nodes(vec![2])));

    let checked = view(&wire);
    let item = checked.value.collection().expect("a collection").items()[0]
        .item()
        .expect("an item")
        .clone();
    let cell = item.cell().expect("a cell");
    assert!(
        matches!(cell.kind(), ValidKind::Icon { icon: Some(Icon::Emoji(glyph)), .. } if glyph == "🦀")
    );
}

#[test]
fn a_cell_holds_leaves_in_stacks() {
    let leaves: model::Content = ui::vstack()
        .child(ui::icon(Icon::HeroIcon("photo".into())))
        .child(ui::text("Holiday"))
        .child(ui::badge("New"))
        .child(ui::time(1_700_000_000))
        .into();
    let wire = encode(
        ui::grid("Pictures", CellSize::Large, Aspect::Square)
            .item(ui::item("p", "Holiday").cell(ui::Cell::leaves(leaves))),
    );
    let checked = view(&wire);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn a_cell_with_more_than_leaves_refuses_the_tree() {
    for leaf in [
        model::Content::from(ui::facts([("a", "b")])),
        ui::progress("Busy").into(),
        ui::divider().into(),
    ] {
        let wire = encode(
            ui::grid("Pictures", CellSize::Small, Aspect::Square)
                .item(ui::item("p", "P").cell(ui::Cell::leaves(leaf))),
        );
        assert_eq!(refusal(&wire), RefusalKind::MisplacedKind);
    }
}

#[test]
fn a_cell_on_a_row_is_dropped() {
    let wire = encode(ui::list("History").item(emoji("crab", "🦀")));
    let checked = view(&wire);
    assert_eq!(kinds(&checked), [DiagnosticKind::MisplacedKind]);
    let item = checked.value.collection().expect("a collection").items()[0]
        .item()
        .expect("an item")
        .clone();
    assert!(item.cell().is_none());
}

#[test]
fn a_result_row_ignores_its_cell() {
    let rows = [emoji("crab", "🦀").scored(1)];
    let encoded = model::encode_results(&rows, |message| Ok(message.to_string()));
    let checked = model::validate_results(&encoded.tree, &Caps::HOST).expect("valid");
    assert_eq!(kinds(&checked), [DiagnosticKind::ViewOnly]);
    assert!(checked.value.items()[0].cell().is_none());
}

#[test]
fn a_grid_with_a_row_size_refuses_the_tree() {
    let mut wire = encode(ui::grid::<Msg>("Emoji", CellSize::Small, Aspect::Square));
    wire.nodes[0]
        .props
        .push(Prop::new("row-size", Value::Text("double".into())));
    assert_eq!(refusal(&wire), RefusalKind::MisplacedKind);
}

#[test]
fn a_cell_s_nodes_count_toward_the_window_s_budget() {
    let keys: Vec<String> = (0..1_000).map(|n| format!("k{n}")).collect();
    let grid = ui::grid::<Msg>("Pictures", CellSize::Small, Aspect::Square).items(
        &keys,
        |key| key.as_str(),
        |key| {
            let leaves: model::Content = ui::vstack()
                .child(ui::icon(Icon::HeroIcon("photo".into())))
                .child(ui::text(key.as_str()))
                .into();
            ui::item(key.as_str(), key.as_str()).cell(ui::Cell::leaves(leaves))
        },
    );
    let request = WindowRequest {
        count: 400,
        ..WindowRequest::default()
    };
    let node: ui::Node<Msg> = window::scope(request, || grid.into());
    let model::Kind::Collection(CollectionNode { items, .. }) = node.kind() else {
        panic!("a collection");
    };
    assert_eq!(
        items.len(),
        250,
        "an item and its three cell nodes take four"
    );
}
