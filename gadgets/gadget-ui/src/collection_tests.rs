// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the builders and the encoding of a view's own nodes: the
//! collection with its sections, items, accessories and empty state, the
//! status line and an inline that stands in a view.

use crate::model;
use crate::ui::{self, Accessory, Tone};
use crate::wire::{WireNode, WireTree};
use crate::{Action, EncodeError, Icon, Slot, Value};

/// A view's messages in these tests: the text they encode to.
type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("every message encodes")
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

fn kinds(wire: &WireTree) -> Vec<&str> {
    wire.nodes.iter().map(|node| node.kind.as_str()).collect()
}

/// Every reference of the table points forward, as the wire rules ask.
fn assert_forward(wire: &WireTree) {
    for (index, node) in wire.nodes.iter().enumerate() {
        let in_props = node.props.iter().flat_map(|prop| match &prop.value {
            Value::Nodes(nodes) => nodes.clone(),
            _ => Vec::new(),
        });
        for reference in node.children.iter().copied().chain(in_props) {
            assert!(
                reference as usize > index,
                "node {index} refers to {reference}, which is not after it"
            );
        }
    }
}

struct Entry {
    id: &'static str,
    expression: &'static str,
}

const HISTORY: [Entry; 2] = [
    Entry {
        id: "h1",
        expression: "2+2",
    },
    Entry {
        id: "h2",
        expression: "6*7",
    },
];

fn history_item(entry: &Entry) -> ui::Item<Msg> {
    ui::item(entry.id, entry.expression).primary("Copy", "copy")
}

#[test]
fn a_list_encodes_its_items_as_children_and_its_sections_as_a_table() {
    let wire = encode(
        ui::list("History")
            .item(ui::item("top", "Top"))
            .section("Today", &HISTORY, |entry| entry.id, history_item)
            .section("Yesterday", &HISTORY[..1], |entry| entry.id, history_item)
            .empty(
                ui::empty("No calculations yet")
                    .description("Copied results show up here")
                    .action("Open help", "help"),
            ),
    );

    assert_eq!(
        kinds(&wire),
        [
            "ts.collection",
            "ts.item",
            "ts.item",
            "ts.item",
            "ts.item",
            "ts.empty"
        ]
    );
    let collection = &wire.nodes[0];
    assert_eq!(collection.children, [1, 2, 3, 4]);
    assert_eq!(prop(collection, "label"), Some(&text("History")));
    assert_eq!(prop(collection, "layout"), Some(&text("rows")));
    assert_eq!(prop(collection, "empty"), Some(&Value::Nodes(vec![5])));
    assert_eq!(prop(collection, "filter"), None, "the gadget filters");
    assert_eq!(prop(collection, "loading"), None);
    assert_eq!(
        prop(collection, "section-titles"),
        Some(&Value::Texts(vec!["Today".into(), "Yesterday".into()]))
    );
    assert_eq!(
        prop(collection, "section-firsts"),
        Some(&Value::Ints(vec![1, 3]))
    );
    assert_eq!(wire.nodes[2].key.as_deref(), Some("h1"));
    assert_eq!(
        prop(&wire.nodes[2], "action.primary.command"),
        Some(&text("copy"))
    );
    let empty = &wire.nodes[5];
    assert_eq!(prop(empty, "title"), Some(&text("No calculations yet")));
    assert_eq!(
        prop(empty, "description"),
        Some(&text("Copied results show up here"))
    );
    assert_eq!(
        prop(empty, "action.primary.label"),
        Some(&text("Open help"))
    );
    assert_eq!(prop(empty, "action.primary.command"), Some(&text("help")));
    assert_forward(&wire);
}

#[test]
fn items_builds_one_item_per_element_in_slice_order() {
    let wire = encode(ui::list("History").items(&HISTORY, |entry| entry.id, history_item));

    assert_eq!(kinds(&wire), ["ts.collection", "ts.item", "ts.item"]);
    assert_eq!(
        prop(&wire.nodes[0], "section-titles"),
        None,
        "a flat list has no table"
    );
    assert_eq!(prop(&wire.nodes[0], "section-firsts"), None);
    let keys: Vec<_> = wire.nodes[1..]
        .iter()
        .map(|node| node.key.as_deref())
        .collect();
    assert_eq!(keys, [Some("h1"), Some("h2")]);
}

#[test]
fn initial_and_loading_are_written_when_set() {
    let wire = encode(
        ui::list("History")
            .items(&HISTORY, |entry| entry.id, history_item)
            .initial("h2")
            .loading(true),
    );

    let collection = &wire.nodes[0];
    assert_eq!(prop(collection, "initial"), Some(&text("h2")));
    assert_eq!(prop(collection, "loading"), Some(&Value::Flag(true)));
}

#[test]
fn filter_matcher_writes_the_filter_property_and_holds_the_matcher() {
    let list = ui::list::<Msg>("History").filter_matcher();
    let node: ui::Node<Msg> = list.into();
    let model::Kind::Collection(collection) = node.kind() else {
        panic!("a collection");
    };
    assert!(collection.matcher.is_some());

    let wire = encode(node);
    assert_eq!(prop(&wire.nodes[0], "filter"), Some(&text("matcher")));
}

#[test]
fn an_item_writes_its_accessories_as_leaf_nodes_after_it() {
    let item = ui::item("parcel", "Parcel")
        .accessory(Accessory::badge("In transit", Tone::Accent))
        .accessory(Accessory::time(1_700_000_000))
        .accessory(Accessory::text("3 kg"))
        .accessory(Accessory::icon(Icon::Emoji("📦".into())));
    let wire = encode(
        ui::list("Parcels")
            .item(item)
            .item(ui::item("next", "Next")),
    );

    assert_eq!(
        kinds(&wire),
        [
            "ts.collection",
            "ts.item",
            "ts.badge",
            "ts.time",
            "ts.text",
            "ts.icon",
            "ts.item"
        ]
    );
    assert_eq!(wire.nodes[0].children, [1, 6]);
    assert_eq!(
        prop(&wire.nodes[1], "accessories"),
        Some(&Value::Nodes(vec![2, 3, 4, 5]))
    );
    assert_eq!(prop(&wire.nodes[2], "label"), Some(&text("In transit")));
    assert_eq!(prop(&wire.nodes[2], "tone"), Some(&text("accent")));
    assert_eq!(
        prop(&wire.nodes[3], "unix-seconds"),
        Some(&Value::Int(1_700_000_000))
    );
    assert_eq!(prop(&wire.nodes[4], "text"), Some(&text("3 kg")));
    assert_eq!(prop(&wire.nodes[5], "icon"), Some(&text("📦")));
    assert_eq!(prop(&wire.nodes[5], "size"), Some(&text("small")));
    assert_eq!(prop(&wire.nodes[6], "accessories"), None);
    assert_forward(&wire);
}

#[test]
fn a_result_row_writes_its_accessories_too() {
    let rows = [ui::item::<Msg>("a", "A")
        .accessory(Accessory::text("x"))
        .scored(1)];
    let encoded = model::encode_results(&rows, |message| Ok(message.to_string()));

    assert_eq!(kinds(&encoded.tree), ["ts.results", "ts.item", "ts.text"]);
    assert_eq!(encoded.tree.nodes[0].children, [1]);
    assert_eq!(
        prop(&encoded.tree.nodes[1], "accessories"),
        Some(&Value::Nodes(vec![2]))
    );
    assert_forward(&encoded.tree);
}

#[test]
fn a_destructive_action_writes_its_flag() {
    let item = ui::item("entry", "2+2")
        .primary("Copy", "copy")
        .delete(Action::labeled("Remove", "remove").destructive());
    let wire = encode(ui::list("History").item(item));

    let item = &wire.nodes[1];
    assert_eq!(
        prop(item, "action.delete.destructive"),
        Some(&Value::Flag(true))
    );
    assert_eq!(prop(item, "action.primary.destructive"), None);

    let action = Action::new("remove").destructive();
    assert!(action.destructive);
    assert!(!Action::new("copy").destructive);
}

#[test]
fn an_inline_stands_in_a_view_before_the_collection() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy", "copy")
        .delete(Action::new("clear").destructive());
    let wire = encode(ui::vstack().child(inline).child(ui::list("History").items(
        &HISTORY,
        |entry| entry.id,
        history_item,
    )));

    assert_eq!(
        kinds(&wire),
        [
            "ts.stack",
            "ts.inline",
            "ts.stack",
            "ts.text",
            "ts.text",
            "ts.collection",
            "ts.item",
            "ts.item"
        ]
    );
    assert_eq!(wire.nodes[0].children, [1, 5]);
    let inline = &wire.nodes[1];
    assert_eq!(inline.key.as_deref(), Some("result"));
    assert_eq!(inline.children, [2]);
    assert_eq!(prop(inline, "title"), Some(&text("4")));
    assert_eq!(prop(inline, "score"), None, "a view's inline has no rank");
    assert_eq!(prop(inline, "action.primary.command"), Some(&text("copy")));
    assert_eq!(
        prop(inline, "action.delete.destructive"),
        Some(&Value::Flag(true))
    );
    assert_forward(&wire);
}

#[test]
fn a_status_node_carries_its_text() {
    let wire = encode(
        ui::vstack()
            .child(ui::status("3 parcels on the way"))
            .child(ui::list("Parcels")),
    );

    assert_eq!(kinds(&wire), ["ts.stack", "ts.status", "ts.collection"]);
    assert_eq!(
        prop(&wire.nodes[1], "text"),
        Some(&text("3 parcels on the way"))
    );
}

#[test]
fn an_empty_state_stands_alone_as_a_node() {
    let wire = encode(
        ui::empty("This calculation is no longer in the history")
            .icon(Icon::HeroIcon("trash".into()))
            .key("gone"),
    );

    assert_eq!(kinds(&wire), ["ts.empty"]);
    let empty = &wire.nodes[0];
    assert_eq!(empty.key.as_deref(), Some("gone"));
    assert_eq!(prop(empty, "icon-kind"), Some(&text("hero-icon")));
    assert_eq!(prop(empty, "icon"), Some(&text("trash")));
    assert_eq!(prop(empty, "action.primary.command"), None);
}

#[test]
fn a_message_that_does_not_encode_fails_the_whole_tree() {
    let node: ui::Node<Msg> = ui::list("History")
        .items(&HISTORY, |entry| entry.id, history_item)
        .into();
    let error = node
        .encode_with(|message| {
            if *message == "copy" {
                Err("not serialisable".to_owned())
            } else {
                Ok(message.to_string())
            }
        })
        .expect_err("the copy message fails");

    assert_eq!(
        error,
        EncodeError {
            slot: Slot::Primary,
            reason: "not serialisable".to_owned()
        }
    );
}

#[test]
fn builders_take_key_and_when() {
    let wire = encode(
        ui::list("History")
            .key("history")
            .when(true, |list| list.loading(true))
            .when_some(Some("h1"), |list, key| list.initial(key)),
    );

    assert_eq!(wire.nodes[0].key.as_deref(), Some("history"));
    assert_eq!(prop(&wire.nodes[0], "loading"), Some(&Value::Flag(true)));
    assert_eq!(prop(&wire.nodes[0], "initial"), Some(&text("h1")));

    let wire = encode(ui::status("x").key("line"));
    assert_eq!(wire.nodes[0].key.as_deref(), Some("line"));
}
