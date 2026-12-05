// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the window of a collection: which items one tree carries for
//! the host's request, what the indices on the wire answer, and what the
//! validator makes of a window.

use crate::ValidateView as _;
use crate::model;
use crate::test_support::{json, refusal_of_view, valid_view_of, view_json};
use std::cell::Cell;

use crate::model::{Caps, DiagnosticKind, RefusalKind, ValidCollection};
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::geometry::{CollectionLayout, RowSize};
use torchsnap_gadget_ui::model::CollectionNode;
use torchsnap_gadget_ui::ui::{self, Accessory};
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_gadget_ui::wire::TreeJson;

type Msg = &'static str;

fn keys(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("k{n}")).collect()
}

/// A plain item with `extra` accessories, so it takes `1 + extra` nodes.
fn item(key: &str, extra: usize) -> ui::Item<Msg> {
    (0..extra).fold(ui::item(key, "Title"), |item, n| {
        item.accessory(Accessory::text(format!("a{n}")))
    })
}

fn list(keys: &[String], extra: usize) -> ui::Collection<'_, Msg> {
    ui::list("Many").items(keys, |key| key.as_str(), move |key| item(key, extra))
}

/// The collection as it turns into a node under `request`.
fn under(request: WindowRequest, list: ui::Collection<'_, Msg>) -> CollectionNode<Msg> {
    let node: ui::Node<Msg> = window::scope(request, || list.into());
    collection_of(node)
}

/// The collection as it turns into a node outside any scope.
fn alone(list: ui::Collection<'_, Msg>) -> CollectionNode<Msg> {
    collection_of(list.into())
}

fn collection_of(node: ui::Node<Msg>) -> CollectionNode<Msg> {
    match node.kind() {
        model::Kind::Collection(collection) => collection.clone(),
        other => panic!("not a collection: {other:?}"),
    }
}

fn item_keys(collection: &CollectionNode<Msg>) -> Vec<&str> {
    collection.items.iter().map(|item| item.key()).collect()
}

fn ask(start: u32, count: u32) -> WindowRequest {
    WindowRequest {
        start,
        count,
        ..WindowRequest::default()
    }
}

// --- whole or windowed -----------------------------------------------------------

#[test]
fn a_long_list_crosses_as_one_window_of_at_most_512_items() {
    let keys = keys(10_000);
    let collection = under(ask(0, 600), list(&keys, 0));
    assert_eq!(collection.items.len(), 512);
    assert_eq!(collection.total.unwrap_or_default(), 10_000);
    assert_eq!(collection.offset, 0);
}

#[test]
fn a_list_within_the_inline_budget_crosses_whole() {
    let keys = keys(300);
    let collection = alone(list(&keys, 0));
    assert_eq!(collection.items.len(), 300);
    assert_eq!(collection.total.unwrap_or_default(), 300);

    let collection = under(ask(100, 10), list(&keys, 0));
    assert_eq!(
        collection.items.len(),
        300,
        "a whole list ignores the window it was asked"
    );
    assert_eq!(collection.offset, 0);
}

#[test]
fn a_list_over_300_items_crosses_as_a_window() {
    let keys = keys(301);
    let collection = alone(list(&keys, 0));
    assert_eq!(collection.items.len(), window::DEFAULT_COUNT as usize);
    assert_eq!(item_keys(&collection)[0], "k0");
    assert_eq!(collection.total.unwrap_or_default(), 301);
}

#[test]
fn a_list_whose_nodes_reach_1000_crosses_as_a_window() {
    // 300 items of 4 nodes take 1 200.
    let keys300 = keys(300);
    let collection = alone(list(&keys300, 3));
    assert_eq!(collection.items.len(), 50);
    assert_eq!(collection.total.unwrap_or_default(), 300);

    // 249 items of 4 nodes and one of 3 take 999 and go whole.
    let keys250 = keys(250);
    let at_999 = ui::list("Many").items(
        &keys250,
        |key| key.as_str(),
        |key| item(key, if key == "k249" { 2 } else { 3 }),
    );
    assert_eq!(alone(at_999).items.len(), 250);

    // 250 items of 4 nodes take exactly 1 000, which is too many.
    let at_1000 = alone(list(&keys250, 3));
    assert_eq!(at_1000.total.unwrap_or_default(), 250);
    assert_eq!(at_1000.items.len(), 50);
}

#[test]
fn the_node_budget_stops_a_window_at_or_under_1000_nodes() {
    let keys = keys(1_000);
    let three_nodes = under(ask(0, 400), list(&keys, 2));
    assert_eq!(three_nodes.items.len(), 333, "999 nodes");

    let two_nodes = under(ask(0, 500), list(&keys, 1));
    assert_eq!(two_nodes.items.len(), 500, "exactly 1 000 nodes");

    let lower = WindowRequest {
        node_budget: 30,
        ..ask(0, 500)
    };
    assert_eq!(under(lower, list(&keys, 1)).items.len(), 15);
    let none = WindowRequest {
        node_budget: 0,
        ..ask(0, 500)
    };
    assert!(under(none, list(&keys, 0)).items.is_empty());
}

#[test]
fn an_empty_list_has_a_total_of_0() {
    let collection = alone(ui::list::<Msg>("Nothing"));
    assert_eq!(collection.total.unwrap_or_default(), 0);
    assert!(collection.items.is_empty());
}

// --- where the window starts --------------------------------------------------

#[test]
fn the_window_starts_where_the_host_asked_and_the_selected_key_does_not_move_it() {
    let keys = keys(10_000);
    let request = WindowRequest {
        selected: Some("k10".into()),
        ..ask(5_000, 24)
    };
    let collection = under(request, list(&keys, 0));
    assert_eq!(collection.offset, 5_000);
    assert_eq!(collection.items.len(), 24);
    assert_eq!(collection.selected_index, Some(10));
    assert_eq!(collection.select_index, None);
}

#[test]
fn a_changed_query_starts_at_the_top_and_drops_the_selected_key() {
    let keys = keys(10_000);
    let request = WindowRequest {
        selected: Some("k6000".into()),
        query_changed: true,
        ..ask(5_000, 24)
    };
    let collection = under(request, list(&keys, 0));
    assert_eq!(collection.offset, 0);
    assert_eq!(collection.selected_index, None);
}

#[test]
fn a_select_effect_centres_the_window_on_its_key() {
    let keys = keys(10_000);
    let request = WindowRequest {
        select: Some("k7000".into()),
        selected: Some("k10".into()),
        query_changed: true,
        ..ask(0, 50)
    };
    let collection = under(request, list(&keys, 0));
    assert_eq!(collection.offset, 6_975);
    assert_eq!(collection.select_index, Some(7_000));
    assert_eq!(
        collection.selected_index, None,
        "the query changed in the same call"
    );

    let gone = WindowRequest {
        select: Some("nowhere".into()),
        ..ask(40, 50)
    };
    let collection = under(gone, list(&keys, 0));
    assert_eq!(collection.select_index, None);
    assert_eq!(collection.offset, 40, "a key that is gone moves nothing");
}

#[test]
fn opening_centres_on_the_remembered_key() {
    let keys = keys(10_000);
    let request = WindowRequest {
        selected: Some("k7000".into()),
        opening: true,
        ..ask(0, 50)
    };
    let collection = under(request, list(&keys, 0));
    assert!(item_keys(&collection).contains(&"k7000"));
    assert_eq!(collection.offset, 6_975);
    assert_eq!(collection.selected_index, Some(7_000));

    let forgotten = WindowRequest {
        selected: Some("gone".into()),
        opening: true,
        ..ask(0, 50)
    };
    let collection = under(forgotten, list(&keys, 0));
    assert_eq!(collection.offset, 0);
    assert_eq!(collection.selected_index, None);
}

#[test]
fn opening_without_a_remembered_key_starts_where_the_host_asks() {
    let keys = keys(10_000);
    let request = WindowRequest {
        opening: true,
        ..ask(1_000, 50)
    };
    assert_eq!(under(request, list(&keys, 0)).offset, 1_000);
    let forgotten = WindowRequest {
        selected: Some("gone".into()),
        opening: true,
        ..ask(1_000, 50)
    };
    assert_eq!(under(forgotten, list(&keys, 0)).offset, 1_000);
}

#[test]
fn the_start_is_clamped_so_the_window_ends_with_the_list() {
    let keys = keys(10_000);
    assert_eq!(under(ask(9_990, 50), list(&keys, 0)).offset, 9_950);
    assert_eq!(under(ask(20_000, 50), list(&keys, 0)).offset, 9_950);
    let centred = WindowRequest {
        select: Some("k3".into()),
        ..ask(500, 50)
    };
    assert_eq!(under(centred, list(&keys, 0)).offset, 0);
}

#[test]
fn the_initial_key_is_answered_by_its_index() {
    let keys = keys(10_000);
    let collection = alone(list(&keys, 0).initial("k3000"));
    assert_eq!(collection.initial_index, Some(3_000));
    assert_eq!(
        collection.offset, 0,
        "the initial key does not move the window"
    );
    assert_eq!(collection.initial, None, "a window carries the index only");

    let short = keys[..3].to_vec();
    let whole = alone(list(&short, 0).initial("k2"));
    assert_eq!(whole.initial_index, Some(2));
    assert_eq!(whole.initial.as_deref(), Some("k2"));

    assert_eq!(alone(list(&keys, 0).initial("gone")).initial_index, None);
}

// --- keys and builds ---------------------------------------------------------------

#[test]
fn only_the_window_s_items_are_built() {
    let keys = keys(10_000);
    let builds = Cell::new(0);
    let lookups = Cell::new(0);
    let counted = ui::list::<Msg>("Many").items(
        &keys,
        |key| {
            lookups.set(lookups.get() + 1);
            key.as_str()
        },
        |key| {
            builds.set(builds.get() + 1);
            item(key, 0)
        },
    );
    let request = WindowRequest {
        selected: Some("k20".into()),
        ..ask(100, 50)
    };
    let collection = under(request, counted);
    assert_eq!(collection.items.len(), 50);
    assert_eq!(builds.get(), 50);
    assert!(lookups.get() > 20, "the selected key was looked up by key");
}

#[test]
fn a_key_scan_compares_cleaned_keys() {
    let keys = vec!["a\u{200B}b".to_owned(), "c".to_owned()];
    let request = WindowRequest {
        selected: Some("ab".into()),
        ..ask(0, 50)
    };
    let collection = under(request, list(&keys, 0));
    assert_eq!(collection.selected_index, Some(0));
}

#[test]
fn a_key_that_cleans_to_nothing_or_is_too_long_never_matches() {
    let keys = vec!["\u{200B}".to_owned(), "k".repeat(129), "ok".to_owned()];
    for wanted in ["", &"k".repeat(129)] {
        let request = WindowRequest {
            selected: Some(wanted.into()),
            ..ask(0, 50)
        };
        assert_eq!(
            under(request, list(&keys, 0)).selected_index,
            None,
            "{wanted:?}"
        );
    }
}

// --- sections -----------------------------------------------------------------------

#[test]
fn the_section_table_is_whole_while_the_window_holds_one_section_s_tail() {
    let keys = keys(10_000);
    let mut sectioned = ui::list::<Msg>("Many");
    for chunk in keys.chunks(1_000) {
        sectioned = sectioned.section(
            format!("From {}", chunk[0]),
            chunk,
            |key| key.as_str(),
            |key| item(key, 0),
        );
    }
    let collection = under(ask(1_990, 50), sectioned);
    assert_eq!(collection.offset, 1_990);
    let firsts: Vec<usize> = collection
        .sections
        .iter()
        .map(|s| s.first as usize)
        .collect();
    assert_eq!(firsts, (0..10).map(|n| n * 1_000).collect::<Vec<_>>());
}

#[test]
fn sections_after_the_4096th_join_the_last() {
    let keys = keys(4_100);
    let mut sectioned = ui::list::<Msg>("Many");
    for key in &keys {
        sectioned = sectioned.section(
            key.as_str(),
            std::slice::from_ref(key),
            |key| key.as_str(),
            |key| item(key, 0),
        );
    }
    let collection = alone(sectioned);
    assert_eq!(collection.sections.len(), 4_096);
    assert_eq!(collection.total.unwrap_or_default(), 4_100);
}

// --- the wire and the validator -------------------------------------------------

/// The tree as JSON values, for asserting what the SDK writes.
fn parsed(tree: &TreeJson) -> serde_json::Value {
    serde_json::from_str(tree.as_str()).expect("the SDK writes JSON")
}

fn encode(node: ui::Node<Msg>) -> TreeJson {
    view_json(node)
}

fn valid(tree: &TreeJson) -> model::Checked<model::ValidView<Icon>> {
    valid_view_of(tree)
}

fn collection(view: &model::ValidView<Icon>) -> &ValidCollection<Icon> {
    view.collection().expect("a collection")
}

#[test]
fn a_window_writes_its_total_offset_and_indices() {
    let keys = keys(10_000);
    let request = WindowRequest {
        selected: Some("k5010".into()),
        select: Some("k5020".into()),
        ..ask(5_000, 24)
    };
    let node = window::scope(request, || list(&keys, 0).initial("k4").into());
    let tree = encode(node);
    let written = parsed(&tree);
    let root = &written["kind"]["ts.collection"];
    assert_eq!(root["total"], 10_000);
    assert_eq!(root["offset"], 5_008);
    assert_eq!(root["selected-index"], 5_010);
    assert_eq!(root["select-index"], 5_020);
    assert_eq!(root["initial-index"], 4);
    assert!(root.get("initial").is_none());
    assert_eq!(root["items"].as_array().expect("items").len(), 24);

    let checked = valid(&tree);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let collection = collection(&checked.value);
    assert_eq!(collection.total(), 10_000);
    assert_eq!(collection.offset(), 5_008);
    assert_eq!(collection.selected_index(), Some(5_010));
    assert_eq!(collection.select_index(), Some(5_020));
    assert_eq!(collection.initial_index(), Some(4));
    assert!(!collection.is_whole());
    assert_eq!(collection.items().len(), 24);
}

#[test]
fn a_whole_list_writes_its_total_and_an_offset_of_zero() {
    let keys = keys(3);
    let tree = encode(list(&keys, 0).into());
    let written = parsed(&tree);
    let root = &written["kind"]["ts.collection"];
    assert_eq!(root["total"], 3);
    assert_eq!(root["offset"], 0);
    assert_eq!(
        root["layout"],
        serde_json::json!({"rows": {"size": "single"}})
    );
    let checked = valid(&tree);
    assert!(collection(&checked.value).is_whole());
}

#[test]
fn rows_writes_the_row_size_class() {
    let keys = keys(3);
    let node: ui::Node<Msg> = list(&keys, 0).rows(RowSize::Triple).into();
    assert_eq!(
        collection_of(node.clone()).layout,
        CollectionLayout::Rows(RowSize::Triple)
    );
    let tree = encode(node);
    assert_eq!(
        parsed(&tree)["kind"]["ts.collection"]["layout"],
        serde_json::json!({"rows": {"size": "triple"}})
    );
    assert_eq!(
        collection(&valid(&tree).value).layout(),
        CollectionLayout::Rows(RowSize::Triple)
    );
}

/// A collection written by hand: `fields` are further members of the
/// collection object, such as `"total":10`, and each key is an item.
fn by_hand(fields: &str, keys: &[&str]) -> TreeJson {
    let items: Vec<String> = keys
        .iter()
        .map(|key| format!(r#"{{"key":"{key}","title":"{key}"}}"#))
        .collect();
    let comma = if fields.is_empty() { "" } else { "," };
    json(format!(
        r#"{{"kind":{{"ts.collection":{{"label":"L","layout":{{"rows":{{}}}},"items":[{}]{comma}{fields}}}}}}}"#,
        items.join(",")
    ))
}

fn refusal(tree: &TreeJson) -> RefusalKind {
    refusal_of_view(tree).kind
}

#[test]
fn a_window_that_does_not_fit_its_total_refuses_the_tree() {
    let cases = [
        ("past the total", r#""total":10,"offset":9"#),
        ("an offset without a total", r#""offset":1"#),
        ("fewer items than sent", r#""total":1"#),
    ];
    for (case, fields) in cases {
        assert_eq!(
            refusal(&by_hand(fields, &["a", "b"])),
            RefusalKind::Window,
            "{case}"
        );
    }
}

#[test]
fn a_window_the_types_cannot_hold_refuses_with_the_field_named() {
    let cases = [
        ("a negative total", r#""total":-1"#, "total"),
        ("a negative offset", r#""total":10,"offset":-1"#, "offset"),
        ("a total past u32", r#""total":4294967296"#, "total"),
    ];
    for (case, fields, name) in cases {
        let refusal = refusal_of_view(&by_hand(fields, &["a", "b"]));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{case}");
        assert!(
            refusal
                .detail
                .starts_with(&format!("view.kind.ts.collection.{name}: ")),
            "{case}: {}",
            refusal.detail
        );
    }
}

#[test]
fn an_index_past_the_total_is_dropped() {
    for name in ["selected-index", "select-index", "initial-index"] {
        let checked = valid(&by_hand(&format!(r#""total":5,"{name}":5"#), &["a"]));
        let collection = collection(&checked.value);
        assert_eq!(collection.selected_index(), None, "{name}");
        assert_eq!(collection.select_index(), None, "{name}");
        assert_eq!(collection.initial_index(), None, "{name}");
        let kinds: Vec<_> = checked.diagnostics.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, [DiagnosticKind::BadPropertyValue], "{name}");
    }
}

#[test]
fn a_window_s_sections_count_over_the_whole_list() {
    let checked = valid(&by_hand(
        r#""total":100,"offset":40,
           "sections":[{"title":"A","first":0},{"title":"B","first":50}]"#,
        &["x", "y"],
    ));
    let runs: Vec<_> = collection(&checked.value)
        .sections()
        .iter()
        .map(|run| (run.title(), run.items()))
        .collect();
    assert_eq!(runs, [(Some("A"), 0..50), (Some("B"), 50..100)]);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);

    assert_eq!(
        refusal(&by_hand(
            r#""total":100,"sections":[{"title":"A","first":101}]"#,
            &["x"],
        )),
        RefusalKind::SectionTable
    );
}

#[test]
fn a_window_keeps_its_total_when_items_past_512_are_cut() {
    let keys = keys(600);
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let checked = valid(&by_hand(r#""total":1000"#, &refs));
    let collection = collection(&checked.value);
    assert_eq!(collection.items().len(), 512);
    assert_eq!(collection.total(), 1_000);
}

#[test]
fn the_host_matcher_filters_only_a_whole_list() {
    let keys = keys(1_000);
    let windowed = encode(list(&keys, 0).filter_matcher().into());
    let checked = valid(&windowed);
    assert!(collection(&checked.value).filter_by("k1").is_none());

    let short = keys[..3].to_vec();
    let whole = encode(list(&short, 0).filter_matcher().into());
    assert!(collection(&valid(&whole).value).filter_by("k1").is_some());
}

#[test]
fn a_scope_ends_with_its_call_and_restores_the_outer_one() {
    let keys = keys(10_000);
    let outer = window::scope(ask(100, 10), || {
        let inner: ui::Node<Msg> = window::scope(ask(200, 10), || list(&keys, 0).into());
        assert_eq!(collection_of(inner).offset, 200);
        let outer: ui::Node<Msg> = list(&keys, 0).into();
        outer
    });
    assert_eq!(collection_of(outer).offset, 100);
    assert_eq!(alone(list(&keys, 0)).offset, 0, "no scope after the call");
}

#[test]
fn validate_view_with_warns_when_the_rest_of_the_tree_crowds_the_window() {
    let keys = keys(10);
    let crowded = |texts: usize| -> ui::Node<Msg> {
        let mut detail = ui::vstack();
        for chunk in 0..texts.div_ceil(200) {
            let mut inner = ui::vstack();
            for n in 0..200.min(texts - chunk * 200) {
                inner = inner.child(ui::text(format!("line {n}")));
            }
            detail = detail.child(inner);
        }
        ui::with_detail(list(&keys, 0), Some(ui::detail("k0", detail))).into()
    };
    let warned = |node: ui::Node<Msg>| {
        node.validate_view_with(|message| Ok(message.to_string()))
            .expect("valid")
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::CrowdedWindow)
    };
    assert!(warned(crowded(1_100)));
    assert!(!warned(crowded(900)));
}

#[test]
fn item_nodes_count_items_with_their_accessories() {
    let keys = keys(4);
    let node: ui::Node<Msg> = ui::vstack()
        .child(ui::text("above"))
        .child(list(&keys, 2))
        .into();
    assert_eq!(node.item_wire_nodes(), 12);
    assert_eq!(ui::Node::<Msg>::from(ui::text("x")).item_wire_nodes(), 0);
}

#[test]
fn a_whole_list_also_keeps_at_most_4096_sections() {
    let one = keys(1);
    let mut sectioned = ui::list::<Msg>("Few");
    for n in 0..4_100 {
        sectioned = sectioned.section(
            format!("s{n}"),
            &[] as &[String],
            |key| key.as_str(),
            |key| item(key, 0),
        );
    }
    let collection = alone(sectioned.items(&one, |key| key.as_str(), |key| item(key, 0)));
    assert_eq!(
        collection.total.unwrap_or_default(),
        1,
        "the list goes whole"
    );
    assert_eq!(collection.sections.len(), 4_096);
}

// --- keys a list owns --------------------------------------------------------------

/// A row whose key is its database row id, which the list writes out.
struct Row {
    id: i64,
    title: &'static str,
}

#[test]
fn a_key_the_callback_writes_out_finds_the_selected_row() {
    let rows: Vec<Row> = (0..10_000)
        .map(|id| Row {
            id: 1_000 + id,
            title: "Row",
        })
        .collect();
    let list = ui::list::<Msg>("Rows").items(
        &rows,
        |row| row.id.to_string(),
        |row| ui::item(row.id.to_string(), row.title),
    );
    let request = WindowRequest {
        selected: Some("8000".into()),
        opening: true,
        count: 50,
        ..WindowRequest::default()
    };
    let collection = under(request, list);
    assert_eq!(collection.selected_index, Some(7_000));
    assert!(item_keys(&collection).contains(&"8000"));
}

#[test]
fn a_borrowed_key_still_compiles() {
    let keys = keys(3);
    let list = ui::list::<Msg>("Keys").section(
        "All",
        &keys,
        |key| key.as_str(),
        |key| ui::item(key.as_str(), "Title"),
    );
    assert_eq!(item_keys(&alone(list)), ["k0", "k1", "k2"]);
}

// --- a list converted outside a scope ------------------------------------------------

#[test]
fn a_long_list_converted_outside_a_scope_is_marked() {
    let keys = keys(10_000);
    let outside = alone(list(&keys, 0));
    assert!(
        outside.unscoped,
        "it carries the default window, not the host's"
    );
    assert_eq!(outside.items.len() as u32, window::DEFAULT_COUNT);

    assert!(!under(ask(0, 50), list(&keys, 0)).unscoped);
    let short = keys[..10].to_vec();
    assert!(
        !alone(list(&short, 0)).unscoped,
        "a whole list loses nothing"
    );

    let node: ui::Node<Msg> = ui::vstack()
        .child(ui::text("above"))
        .child(list(&keys, 0))
        .into();
    assert!(window::built_outside_scope(&node));
    let scoped: ui::Node<Msg> =
        window::scope(ask(0, 50), || ui::vstack().child(list(&keys, 0)).into());
    assert!(!window::built_outside_scope(&scoped));
}

/// `count` sections, each starting one item further, over a list of two
/// items that claims `total` of them.
fn many_sections(count: usize) -> TreeJson {
    let sections: Vec<String> = (0..count)
        .map(|n| format!(r#"{{"title":"S{n}","first":{n}}}"#))
        .collect();
    by_hand(
        &format!(r#""total":20000,"sections":[{}]"#, sections.join(",")),
        &["x", "y"],
    )
}

#[test]
fn sections_past_the_4096th_join_the_last_one() {
    let checked = valid(&many_sections(5_000));

    let runs = collection(&checked.value).sections();
    assert_eq!(runs.len(), Caps::HOST.sections());
    let last = runs.last().expect("sections");
    assert_eq!(last.title(), Some("S4095"));
    assert_eq!(
        last.items(),
        4_095..20_000,
        "the later sections' items join it"
    );
    let kinds: Vec<_> = checked.diagnostics.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::SectionsMerged]);
}

#[test]
fn the_sections_of_a_whole_tree_are_capped_at_16384_list_elements() {
    valid(&many_sections(16_384));
    assert_eq!(
        refusal(&many_sections(16_385)),
        RefusalKind::TooManyListElements
    );
}

#[test]
fn the_sdk_sends_at_most_the_sections_the_host_keeps() {
    assert_eq!(Caps::HOST.sections(), 4_096);
    assert_eq!(torchsnap_gadget_ui::ui::MAX_SECTIONS, Caps::HOST.sections());
    let mut starts: Vec<usize> = (0..5_000).collect();
    assert_eq!(
        torchsnap_gadget_ui::model::merge_sections(&mut starts, 4_096),
        904
    );
    assert_eq!(starts.len(), 4_096);
    assert_eq!(starts.last(), Some(&4_095));
}

#[test]
fn an_index_the_type_cannot_hold_refuses_with_the_field_named() {
    for name in ["selected-index", "select-index", "initial-index"] {
        for raw in [-1, i64::MIN, i64::from(u32::MAX) + 1] {
            let refusal =
                refusal_of_view(&by_hand(&format!(r#""total":5,"{name}":{raw}"#), &["a"]));
            assert_eq!(refusal.kind, RefusalKind::Decode, "{name} {raw}");
            assert!(
                refusal
                    .detail
                    .starts_with(&format!("view.kind.ts.collection.{name}: ")),
                "{name} {raw}: {}",
                refusal.detail
            );
        }
    }
}
