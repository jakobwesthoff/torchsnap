// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the writer: the JSON a tree, an inline, the rows of a response
//! and a catalog become, and what a message that does not encode does.

use serde_json::{Value, json};

type Msg = &'static str;

use crate::model;
use crate::ui::{self, Actions, InlineTree, Line, ListEntry, list_entry};
use crate::wire::TreeJson;
use crate::{EncodeError, encode_inline, encode_tree};
use torchsnap_ui_kit::Icon;

fn json_of(tree: &TreeJson) -> Value {
    serde_json::from_str(tree.as_str()).expect("the writer writes JSON")
}

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

/// A list entry whose primary action sends `message`.
fn entry(key: &str, message: Msg) -> ui::Primitive<Msg> {
    list_entry(ListEntry {
        actions: Actions::new().primary("Open", message),
        ..ListEntry::new(key, line(key))
    })
}

fn pass(message: &Msg) -> Result<String, String> {
    if *message == "fail" {
        Err("no".to_owned())
    } else {
        Ok((*message).to_owned())
    }
}

// ---- trees and inline views ------------------------------------------------------

#[test]
fn a_tree_is_written_as_primitives_with_its_commands_converted() {
    let tree = json_of(&encode_tree(&entry("a", "open-a"), pass).expect("encodes"));
    assert_eq!(tree["actionable"]["key"], "a");
    assert_eq!(
        tree["actionable"]["actions"]["primary"]["command"],
        "open-a"
    );
}

#[test]
fn a_tree_whose_message_fails_names_no_slot() {
    assert_eq!(
        encode_tree(&entry("a", "fail"), pass),
        Err(EncodeError {
            slot: None,
            reason: "no".to_owned()
        })
    );
}

#[test]
fn an_inline_is_written_with_its_key_title_score_actions_and_content() {
    let inline = InlineTree::new("answer", line("4"), entry("value", "copy-value"))
        .scored(900)
        .with_actions(Actions::new().copy("copy"));
    let tree = json_of(&encode_inline(&inline, pass).expect("encodes"));
    assert_eq!(tree["key"], "answer");
    assert_eq!(tree["title"], "4");
    assert_eq!(tree["score"], 900);
    assert_eq!(tree["actions"], json!({ "copy": { "command": "copy" } }));
    assert_eq!(
        tree["content"]["actionable"]["actions"]["primary"]["command"],
        "copy-value"
    );
}

#[test]
fn the_same_tree_is_written_as_the_same_text_and_the_same_fingerprint() {
    let first = encode_tree(&entry("a", "go"), pass).expect("encodes");
    let second = encode_tree(&entry("a", "go"), pass).expect("encodes");
    assert_eq!(first, second);
    assert_eq!(first.fingerprint(), second.fingerprint());
}

// ---- results and catalog --------------------------------------------------------

fn rows_of(rows: &[crate::Scored<Msg>]) -> model::EncodedResults {
    model::encode_results(rows, |message| Ok((*message).to_owned()))
}

#[test]
fn rows_are_written_with_their_score() {
    let rows = [
        ui::item::<Msg>("a", "A")
            .primary("Open", "open")
            .scored(900),
        ui::item("b", "B").scored(5),
    ];
    let encoded = rows_of(&rows);
    assert!(encoded.dropped.is_empty());
    let tree = json_of(&encoded.tree);
    assert_eq!(tree["items"][0]["score"], 900);
    assert_eq!(tree["items"][0]["item"]["key"], "a");
    assert_eq!(
        tree["items"][0]["item"]["actions"],
        json!({"primary": {"label": "Open", "command": "open"}})
    );
    assert_eq!(tree["items"][1]["score"], 5);
}

#[test]
fn rows_past_the_row_cap_are_left_out_and_counted() {
    let cap = crate::limits::MAX_QUERY_ROWS;
    let rows: Vec<_> = (0..cap + 2)
        .map(|index| ui::item::<Msg>(format!("k{index}"), "T").scored(1))
        .collect();
    let encoded = rows_of(&rows);
    let tree = json_of(&encoded.tree);
    assert_eq!(tree["items"].as_array().map(Vec::len), Some(cap));
    assert_eq!(
        tree["items"][cap - 1]["item"]["key"],
        format!("k{}", cap - 1)
    );
    assert_eq!(encoded.cut, 2);

    let entries: Vec<_> = (0..crate::limits::MAX_CATALOG_ENTRIES + 1)
        .map(|index| ui::item::<Msg>(format!("k{index}"), "T"))
        .collect();
    let catalog = model::encode_catalog(&entries, |message| Ok((*message).to_owned()));
    assert_eq!(catalog.cut, 1);
    assert_eq!(rows_of(&rows[..cap]).cut, 0);
}

#[test]
fn highlights_outside_their_text_are_left_out_and_the_rest_stay() {
    // "a😀" is 3 UTF-16 units; the subtitle is missing, so none of its
    // offsets lie inside it.
    let rows = [ui::item::<Msg>("a", "a😀")
        .title_highlights(vec![0, 2, 3, 99])
        .subtitle_highlights(vec![0])
        .scored(1)];
    let tree = json_of(&rows_of(&rows).tree);
    assert_eq!(tree["items"][0]["item"]["title_highlights"], json!([0, 2]));
    assert!(
        tree["items"][0]["item"]
            .get("subtitle_highlights")
            .is_none()
    );
}

#[test]
fn a_catalog_is_a_list_of_rows_without_a_score() {
    let entries = [
        ui::item::<Msg>("greet", "Say Hello")
            .subtitle("Hello World")
            .icon(Icon::Hero("hand-raised".into()))
            .title_highlights(vec![0, 4])
            .keywords(["hello", "greet"])
            .primary("Run", "msg-1")
            .copy("msg-2"),
        ui::item("quit", "Quit"),
    ];
    let encoded = model::encode_catalog(&entries, |message| Ok((*message).to_owned()));
    assert!(encoded.dropped.is_empty());
    let tree = json_of(&encoded.tree);
    let greet = &tree["items"][0];
    assert!(greet.get("score").is_none());
    assert_eq!(greet["item"]["title"], "Say Hello");
    assert_eq!(greet["item"]["subtitle"], "Hello World");
    assert_eq!(greet["item"]["icon"], json!({"hero": "hand-raised"}));
    assert_eq!(greet["item"]["title_highlights"], json!([0, 4]));
    assert_eq!(greet["item"]["keywords"], json!(["hello", "greet"]));
    assert_eq!(greet["item"]["actions"]["primary"]["command"], "msg-1");
    assert_eq!(greet["item"]["actions"]["copy"]["command"], "msg-2");
    assert_eq!(tree["items"][1]["item"]["key"], "quit");
}

#[test]
fn a_catalog_entry_whose_message_fails_is_dropped_and_the_others_stay() {
    let entries = [
        ui::item::<Msg>("bad", "Bad").primary("Run", "fail"),
        ui::item("good", "Good").primary("Run", "fine"),
    ];
    let encoded = model::encode_catalog(&entries, |message| {
        if *message == "fail" {
            Err("no".to_owned())
        } else {
            Ok((*message).to_owned())
        }
    });
    assert_eq!(encoded.dropped.len(), 1);
    assert_eq!(encoded.dropped[0].key, "bad");
    assert_eq!(
        encoded.dropped[0].error.slot,
        Some(torchsnap_ui_kit::Slot::Primary)
    );
    let tree = json_of(&encoded.tree);
    assert_eq!(tree["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(tree["items"][0]["item"]["key"], "good");
}

#[test]
fn an_empty_catalog_is_an_empty_list() {
    let encoded = model::encode_catalog::<Msg>(&[], |message| Ok((*message).to_owned()));
    assert_eq!(json_of(&encoded.tree), json!({"items": []}));
}

#[test]
fn a_catalog_entry_encodes_like_its_row_but_for_the_score() {
    let entry = || ui::item::<Msg>("a", "A").subtitle("s").primary("Go", "go");
    let catalog = json_of(&model::encode_catalog(&[entry()], |m| Ok((*m).to_owned())).tree);
    let rows = json_of(&rows_of(&[entry().scored(3)]).tree);
    assert_eq!(catalog["items"][0]["item"], rows["items"][0]["item"]);
}

// ---- counting nodes ----------------------------------------------------------------

#[test]
fn rows_are_counted_as_the_host_caps_them() {
    let rows = [ui::item::<Msg>("a", "A").scored(1)];
    let results: crate::item::Results<String> =
        serde_json::from_str(rows_of(&rows).tree.as_str()).expect("decodes");
    // the results root and the row
    assert_eq!(results.wire_nodes(), 2);
}

#[test]
fn a_tree_text_reports_its_length_and_gives_the_text_back() {
    let tree = TreeJson::from_json("{}");
    assert_eq!(tree.len(), 2);
    assert!(!tree.is_empty());
    assert_eq!(tree.into_string(), "{}");
    assert!(TreeJson::from_json("").is_empty());
    assert_eq!(TreeJson::from_json("").len(), 0);
}
