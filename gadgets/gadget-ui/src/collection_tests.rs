// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of how a collection, its items, an inline and an empty state are
//! written into a view's JSON.

use serde_json::{Value, json};

use crate::EncodeError;
use crate::model;
use crate::ui::{self, Accessory, Tone};
use torchsnap_ui_kit::{Action, Icon, Slot};

/// A view's messages in these tests: the text they encode to.
type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> Value {
    let tree = node
        .into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("every message encodes");
    serde_json::from_str(tree.as_str()).expect("a tree is JSON")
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
fn a_list_writes_its_items_its_sections_and_its_empty_state() {
    let tree = encode(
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

    let collection = &tree["kind"]["ts.collection"];
    assert_eq!(collection["label"], "History");
    assert_eq!(collection["total"], 4);
    assert_eq!(collection["layout"], json!({"rows": {"size": "single"}}));
    assert_eq!(
        collection["sections"],
        json!([{"title": "Today", "first": 1}, {"title": "Yesterday", "first": 3}])
    );
    let keys: Vec<&str> = collection["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["key"].as_str().expect("a key"))
        .collect();
    assert_eq!(keys, ["top", "h1", "h2", "h1"]);
    assert_eq!(
        collection["items"][1]["actions"]["primary"],
        json!({"label": "Copy", "command": "copy"})
    );
    assert_eq!(
        collection["empty"],
        json!({"title": "No calculations yet", "description": "Copied results show up here"})
    );
    assert_eq!(
        collection["empty-action"],
        json!({"label": "Open help", "command": "help"})
    );
    assert!(collection.get("matcher").is_none(), "the gadget filters");
    assert!(collection.get("loading").is_none());
}

#[test]
fn a_flat_list_has_no_sections() {
    let tree = encode(ui::list("History").items(&HISTORY, |entry| entry.id, history_item));
    let collection = tree["kind"]["ts.collection"]
        .as_object()
        .expect("a collection");
    assert!(!collection.contains_key("sections"));
    assert_eq!(collection["items"].as_array().map(Vec::len), Some(2));
}

#[test]
fn initial_and_loading_are_written_when_set() {
    let tree = encode(
        ui::list("History")
            .items(&HISTORY, |entry| entry.id, history_item)
            .initial("h2")
            .loading(true),
    );
    let collection = &tree["kind"]["ts.collection"];
    assert_eq!(collection["initial"], "h2");
    assert_eq!(collection["loading"], true);
}

#[test]
fn filter_matcher_writes_the_matcher_flag_and_holds_the_matcher() {
    let node: ui::Node<Msg> = ui::list::<Msg>("History").filter_matcher().into();
    let model::Kind::Collection(collection) = node.kind() else {
        panic!("a collection");
    };
    assert!(collection.matcher.is_some());

    let tree = encode(node);
    assert_eq!(tree["kind"]["ts.collection"]["matcher"], true);
}

#[test]
fn the_matcher_flag_is_read_back_as_the_matcher() {
    let node: ui::Node<Msg> = ui::list::<Msg>("History").filter_matcher().into();
    let text = node
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes");
    let back: ui::Node<String> = serde_json::from_str(text.as_str()).expect("decodes");
    let model::Kind::Collection(collection) = back.kind() else {
        panic!("a collection");
    };
    assert!(collection.matcher.is_some());
}

#[test]
fn what_never_reaches_the_wire_is_not_written() {
    let mut node: ui::Node<Msg> = ui::list::<Msg>("History").into();
    if let model::Kind::Collection(_) = node.kind() {
        node = ui::list::<Msg>("History").into();
    }
    let tree = encode(node);
    assert!(tree["kind"]["ts.collection"].get("unscoped").is_none());
}

#[test]
fn an_item_writes_its_accessories_in_order() {
    let item = ui::item("parcel", "Parcel")
        .accessory(Accessory::badge("In transit", Tone::Accent))
        .accessory(Accessory::time(1_700_000_000))
        .accessory(Accessory::text("3 kg"))
        .accessory(Accessory::icon(Icon::Emoji("📦".into())));
    let tree = encode(
        ui::list("Parcels")
            .item(item)
            .item(ui::item("next", "Next")),
    );

    let items = &tree["kind"]["ts.collection"]["items"];
    assert_eq!(
        items[0]["accessories"],
        json!([
            {"badge": {"label": "In transit", "tone": "accent"}},
            {"time": {"unix-seconds": 1_700_000_000}},
            {"text": "3 kg"},
            {"icon": {"icon": {"emoji": "📦"}}}
        ])
    );
    assert!(items[1].get("accessories").is_none());
}

#[test]
fn a_result_row_writes_its_accessories_too() {
    let rows = [ui::item::<Msg>("a", "A")
        .accessory(Accessory::text("x"))
        .scored(1)];
    let encoded = model::encode_results(&rows, |message| Ok(message.to_string()));
    let tree: Value = serde_json::from_str(encoded.tree.as_str()).expect("JSON");
    assert_eq!(
        tree["items"][0]["item"]["accessories"],
        json!([{"text": "x"}])
    );
}

#[test]
fn a_destructive_action_writes_its_flag() {
    let item = ui::item("entry", "2+2")
        .primary("Copy", "copy")
        .delete(Action::labeled("Remove", "remove").destructive());
    let tree = encode(ui::list("History").item(item));

    let actions = &tree["kind"]["ts.collection"]["items"][0]["actions"];
    assert_eq!(actions["delete"]["destructive"], true);
    assert!(actions["primary"].get("destructive").is_none());

    let action = Action::new("remove").destructive();
    assert!(action.destructive);
    assert!(!Action::new("copy").destructive);
}

#[test]
fn an_inline_stands_in_a_view_before_the_collection() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy", "copy")
        .delete(Action::new("clear").destructive());
    let tree = encode(ui::vstack().child(inline).child(ui::list("History").items(
        &HISTORY,
        |entry| entry.id,
        history_item,
    )));

    let children = &tree["kind"]["ts.stack"]["children"];
    let inline = &children[0];
    assert_eq!(inline["key"], "result");
    let body = &inline["kind"]["ts.inline"];
    assert_eq!(body["title"], "4");
    assert_eq!(body["actions"]["primary"]["command"], "copy");
    assert_eq!(body["actions"]["delete"]["destructive"], true);
    assert!(children[1]["kind"]["ts.collection"].is_object());
}

#[test]
fn a_status_node_carries_its_text() {
    let tree = encode(
        ui::vstack()
            .child(ui::status("3 parcels on the way"))
            .child(ui::list("Parcels")),
    );
    assert_eq!(
        tree["kind"]["ts.stack"]["children"][0]["kind"]["ts.status"],
        json!({"text": "3 parcels on the way"})
    );
}

#[test]
fn an_empty_state_stands_alone_as_a_node() {
    let tree = encode(
        ui::empty("This calculation is no longer in the history")
            .icon(Icon::HeroIcon("trash".into()))
            .key("gone"),
    );
    assert_eq!(tree["key"], "gone");
    assert_eq!(
        tree["kind"]["ts.empty"],
        json!({"title": "This calculation is no longer in the history", "icon": {"hero-icon": "trash"}})
    );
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
    let tree = encode(
        ui::list("History")
            .key("history")
            .when(true, |list| list.loading(true))
            .when_some(Some("h1"), |list, key| list.initial(key)),
    );
    assert_eq!(tree["key"], "history");
    assert_eq!(tree["kind"]["ts.collection"]["loading"], true);
    assert_eq!(tree["kind"]["ts.collection"]["initial"], "h1");

    assert_eq!(encode(ui::status("x").key("line"))["key"], "line");
}
