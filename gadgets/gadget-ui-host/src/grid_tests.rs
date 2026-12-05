// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the grid: its builder, the cells of its items on the wire and
//! what the validator accepts in a cell.

use crate::model;
use crate::model::{DiagnosticKind, RefusalKind, ValidKind};
use crate::test_support::{results_json, valid_results, valid_view, view_json, view_refusal};
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::geometry::{Aspect, CellSize, CollectionLayout, RowSize};
use torchsnap_gadget_ui::model::CollectionNode;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::window::{self, WindowRequest};

type Msg = &'static str;

fn view(node: impl Into<ui::Node<Msg>>) -> model::Checked<model::ValidView<Icon>> {
    valid_view(node)
}

fn refusal(node: impl Into<ui::Node<Msg>>) -> RefusalKind {
    view_refusal(node).kind
}

fn kinds<T>(checked: &model::Checked<T>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

/// The tree a node is written as, as JSON values.
fn written(node: impl Into<ui::Node<Msg>>) -> serde_json::Value {
    serde_json::from_str(view_json(node).as_str()).expect("the SDK writes JSON")
}

fn emoji(key: &'static str, glyph: &str) -> ui::Item<Msg> {
    ui::item(key, key).cell(ui::Cell::icon(Icon::Emoji(glyph.into())))
}

#[test]
fn a_grid_writes_its_layout_cell_size_and_aspect() {
    let node: ui::Node<Msg> = ui::grid("Emoji", CellSize::Medium, Aspect::Landscape)
        .item(emoji("crab", "🦀"))
        .into();
    assert_eq!(
        written(node.clone())["kind"]["ts.collection"]["layout"],
        serde_json::json!({"grid": {"size": "medium", "aspect": "landscape"}})
    );

    let checked = view(node);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let collection = checked.value.collection().expect("a collection");
    assert_eq!(
        collection.layout(),
        CollectionLayout::Grid(CellSize::Medium, Aspect::Landscape)
    );
}

#[test]
fn a_list_lays_out_rows_of_its_size() {
    let collection = view(ui::list::<Msg>("History").rows(RowSize::Double)).value;
    assert_eq!(
        collection.collection().expect("a collection").layout(),
        CollectionLayout::Rows(RowSize::Double)
    );
}

#[test]
fn a_cell_is_a_node_inside_its_item() {
    let node: ui::Node<Msg> = ui::grid("Emoji", CellSize::Small, Aspect::Square)
        .item(emoji("crab", "🦀"))
        .into();
    let item = &written(node.clone())["kind"]["ts.collection"]["items"][0];
    assert_eq!(
        item["cell"]["kind"]["ts.icon"]["icon"],
        serde_json::json!({"emoji": "🦀"})
    );

    let checked = view(node);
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
    let checked = view(
        ui::grid("Pictures", CellSize::Large, Aspect::Square)
            .item(ui::item("p", "Holiday").cell(ui::Cell::leaves(leaves))),
    );
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn a_cell_with_more_than_leaves_refuses_the_tree() {
    for leaf in [
        model::Content::from(ui::facts([("a", "b")])),
        ui::progress("Busy").into(),
        ui::divider().into(),
    ] {
        let grid = ui::grid("Pictures", CellSize::Small, Aspect::Square)
            .item(ui::item("p", "P").cell(ui::Cell::leaves(leaf)));
        assert_eq!(refusal(grid), RefusalKind::MisplacedKind);
    }
}

#[test]
fn a_cell_on_a_row_is_dropped() {
    let checked = view(ui::list("History").item(emoji("crab", "🦀")));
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
    let checked = valid_results(&results_json(&rows));
    assert_eq!(kinds(&checked), [DiagnosticKind::ViewOnly]);
    assert!(checked.value.items()[0].cell().is_none());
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
