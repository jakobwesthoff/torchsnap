// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the writer: the JSON a tree, an inline, the rows of a response
//! and a catalog become, and what a message that does not encode does.

use serde_json::{Value, json};

use crate::Never;
use crate::model;
use crate::ui::{self, FactValue, Gap};
use crate::wire::TreeJson;
use torchsnap_ui_kit::Icon;

fn encode(node: impl Into<ui::Node<Never>>) -> Value {
    json_of(&node.into().encode())
}

fn json_of(tree: &TreeJson) -> Value {
    serde_json::from_str(tree.as_str()).expect("a tree is JSON")
}

#[test]
fn a_node_is_its_key_and_its_kind() {
    assert_eq!(
        encode(ui::divider().key("rule")),
        json!({"key": "rule", "kind": {"ts.divider": {}}})
    );
    assert_eq!(encode(ui::spacer()), json!({"kind": {"ts.spacer": {}}}));
}

#[test]
fn children_nest_in_their_parent() {
    let tree = encode(
        ui::vstack()
            .child(ui::text("a"))
            .child(ui::hstack().child(ui::text("b"))),
    );
    assert_eq!(
        tree,
        json!({"kind": {"ts.stack": {"axis": "vertical", "gap": "small", "align": "start", "children": [
            {"kind": {"ts.text": {"text": "a", "style": "body", "tone": "normal"}}},
            {"kind": {"ts.stack": {"axis": "horizontal", "gap": "small", "align": "start", "children": [
                {"kind": {"ts.text": {"text": "b", "style": "body", "tone": "normal"}}}
            ]}}}
        ]}}})
    );
}

#[test]
fn a_stack_writes_axis_gap_and_alignment() {
    let tree = encode(ui::hstack().gap(Gap::Large).align(ui::Align::End));
    assert_eq!(
        tree["kind"]["ts.stack"],
        json!({"axis": "horizontal", "gap": "large", "align": "end"})
    );
}

#[test]
fn a_text_writes_its_content_style_tone_highlights_and_line_limit() {
    let tree = encode(
        ui::text("héllo")
            .mono()
            .danger()
            .highlights(vec![0, 2])
            .max_lines(3),
    );
    assert_eq!(
        tree["kind"]["ts.text"],
        json!({"text": "héllo", "style": "mono", "tone": "danger", "highlights": [0, 2], "max-lines": 3})
    );
}

#[test]
fn the_optional_fields_of_a_text_are_left_out_when_they_are_not_set() {
    let tree = encode(ui::text("x"));
    let text = tree["kind"]["ts.text"].as_object().expect("a text");
    assert!(!text.contains_key("highlights"));
    assert!(!text.contains_key("max-lines"));
}

#[test]
fn every_text_style_and_tone_has_its_name() {
    let styles = [
        (ui::TextStyle::Body, "body"),
        (ui::TextStyle::Caption, "caption"),
        (ui::TextStyle::Title, "title"),
        (ui::TextStyle::Display, "display"),
        (ui::TextStyle::Mono, "mono"),
    ];
    for (style, name) in styles {
        assert_eq!(
            encode(ui::text("x").style(style))["kind"]["ts.text"]["style"],
            name
        );
    }
    let tones = [
        (ui::Tone::Normal, "normal"),
        (ui::Tone::Muted, "muted"),
        (ui::Tone::Accent, "accent"),
        (ui::Tone::Success, "success"),
        (ui::Tone::Warning, "warning"),
        (ui::Tone::Danger, "danger"),
    ];
    for (tone, name) in tones {
        assert_eq!(
            encode(ui::badge("x").tone(tone))["kind"]["ts.badge"]["tone"],
            name
        );
    }
}

#[test]
fn an_icon_writes_its_kind_and_value_as_one_tagged_field() {
    let tree = encode(
        ui::icon(Icon::HeroIcon("bolt".into()))
            .small()
            .accent()
            .label("power"),
    );
    assert_eq!(
        tree["kind"]["ts.icon"],
        json!({"icon": {"hero-icon": "bolt"}, "size": "small", "tone": "accent", "label": "power"})
    );
    let kinds = [
        (Icon::HeroIcon("a".into()), "hero-icon"),
        (Icon::DataUrl("a".into()), "data-url"),
        (Icon::AssetIcon("a".into()), "asset-icon"),
        (Icon::Emoji("a".into()), "emoji"),
        (Icon::AppIcon("a".into()), "app-icon"),
    ];
    for (icon, name) in kinds {
        assert_eq!(
            encode(ui::icon(icon))["kind"]["ts.icon"]["icon"],
            json!({ name: "a" })
        );
    }
}

#[test]
fn badge_progress_and_time_write_their_fields() {
    assert_eq!(
        encode(ui::badge("new").success())["kind"]["ts.badge"],
        json!({"label": "new", "tone": "success"})
    );
    assert_eq!(
        encode(ui::progress("copy").fraction(0.25))["kind"]["ts.progress"],
        json!({"label": "copy", "fraction": 0.25})
    );
    assert_eq!(
        encode(ui::progress("copy"))["kind"]["ts.progress"],
        json!({"label": "copy"}),
        "an indeterminate bar has no fraction"
    );
    assert_eq!(
        encode(ui::time(1_700_000_000).date_time())["kind"]["ts.time"],
        json!({"unix-seconds": 1_700_000_000, "style": "date-time"})
    );
}

#[test]
fn a_fraction_that_is_not_a_number_is_written_as_no_fraction() {
    for fraction in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let tree = encode(ui::progress("copy").fraction(fraction));
        assert_eq!(
            tree["kind"]["ts.progress"]["fraction"],
            Value::Null,
            "{fraction}"
        );
    }
}

#[test]
fn facts_write_one_line_each_with_a_text_or_a_time() {
    let tree = encode(ui::facts([
        ("Name", FactValue::from("Ada")),
        ("Seen", FactValue::from(ui::time(5).date())),
    ]));
    assert_eq!(
        tree["kind"]["ts.facts"],
        json!({"facts": [
            {"label": "Name", "value": {"text": "Ada"}},
            {"label": "Seen", "value": {"time": {"unix-seconds": 5, "style": "date"}}}
        ]})
    );
}

#[test]
fn an_inline_is_written_with_its_score_title_actions_and_content() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", 1u8)
        .scored(1000);
    let tree = json_of(
        &inline
            .encode_with(|m| Ok(format!("copy:{m}")))
            .expect("encodes"),
    );
    assert_eq!(tree["score"], 1000);
    let inline = &tree["inline"];
    assert_eq!(inline["key"], "result");
    assert_eq!(inline["title"], "4");
    assert_eq!(
        inline["actions"],
        json!({"primary": {"label": "Copy to Clipboard", "command": "copy:1"}})
    );
    assert_eq!(
        inline["content"]["kind"]["ts.stack"]["children"][0]["kind"]["ts.text"]["text"],
        "4"
    );
}

#[test]
fn an_unscored_inline_is_written_with_the_score_zero() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"));
    let tree = json_of(
        &inline
            .encode_with(|m: &u8| Ok(m.to_string()))
            .expect("encodes"),
    );
    assert_eq!(tree["score"], 0);
}

#[test]
fn a_message_that_fails_to_encode_names_the_slot() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy", 1u8)
        .delete(2u8)
        .scored(1);
    let error = inline
        .encode_with(|m| {
            if *m == 2 {
                Err("no".to_owned())
            } else {
                Ok(m.to_string())
            }
        })
        .expect_err("the delete message fails");
    assert_eq!(error.slot, torchsnap_ui_kit::Slot::Delete);
    assert_eq!(error.reason, "no");
    assert_eq!(error.to_string(), "the delete action does not encode: no");
}

#[test]
fn the_same_tree_is_written_as_the_same_text_and_the_same_fingerprint() {
    let build = || {
        ui::vstack()
            .child(ui::text("a"))
            .child(ui::badge("b"))
            .key("k")
    };
    let (one, two) = (build().into(), build().into());
    let (one, two): (ui::Node<Never>, ui::Node<Never>) = (one, two);
    assert_eq!(one.encode(), two.encode());
    assert_eq!(one.encode().fingerprint(), two.encode().fingerprint());
    let other: ui::Node<Never> = ui::vstack().child(ui::text("a")).into();
    assert_ne!(one.encode().fingerprint(), other.encode().fingerprint());
}

#[test]
fn an_image_names_its_key_and_never_carries_its_bytes() {
    let bytes = || {
        encode(ui::image(
            ui::ImageRef::bytes("pic", vec![7u8; 1_000]),
            ui::Alt::decorative(),
        ))
    };
    let small = encode(ui::image(
        ui::ImageRef::bytes("pic", vec![7u8; 1]),
        ui::Alt::decorative(),
    ));
    assert_eq!(bytes(), small, "the text does not depend on the byte count");
    assert_eq!(
        small["kind"]["ts.image"],
        json!({"source": {"key": "pic"}, "alt": "decorative", "fit": "contain"})
    );
    let asset = encode(ui::image(ui::ImageRef::asset("a.png"), ui::Alt::text("A")));
    assert_eq!(
        asset["kind"]["ts.image"]["source"],
        json!({"asset": "a.png"})
    );
    assert_eq!(asset["kind"]["ts.image"]["alt"], json!({"text": "A"}));
}

// ---- results and catalog --------------------------------------------------------

type Msg = &'static str;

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
fn a_catalog_is_a_list_of_rows_without_a_score() {
    let entries = [
        ui::item::<Msg>("greet", "Say Hello")
            .subtitle("Hello World")
            .icon(Icon::HeroIcon("hand-raised".into()))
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
    assert_eq!(greet["item"]["icon"], json!({"hero-icon": "hand-raised"}));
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
        torchsnap_ui_kit::Slot::Primary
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
fn nodes_are_counted_as_the_host_caps_them() {
    let node: ui::Node<Msg> = ui::vstack()
        .child(ui::text("a"))
        .child(
            ui::list("L")
                .item(
                    ui::item("a", "A")
                        .accessory(ui::Accessory::text("t"))
                        .accessory(ui::Accessory::time(1)),
                )
                .item(ui::item("b", "B"))
                .empty(ui::empty("none")),
        )
        .into();
    // the stack, the text, the collection, two items with two accessories,
    // and the empty state
    assert_eq!(node.wire_nodes(), 1 + 1 + 1 + 3 + 1 + 1);
    assert_eq!(node.item_wire_nodes(), 3 + 1);
    let rows = [ui::item::<Msg>("a", "A").scored(1)];
    let results: crate::item::Results<String> =
        serde_json::from_str(rows_of(&rows).tree.as_str()).expect("decodes");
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
