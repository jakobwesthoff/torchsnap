// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the encoder into the wire table and of the text dump.

use crate::model;
use crate::ui::{self, FactValue, Gap};
use crate::wire::{WireNode, WireTree};
use crate::{Action, Icon, Never, Prop, Value};

fn encode(node: impl Into<ui::Node<Never>>) -> WireTree {
    node.into().encode()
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

#[test]
fn a_lone_node_is_the_root_at_index_zero() {
    let wire = encode(ui::divider().key("rule"));
    assert_eq!(wire.nodes.len(), 1);
    assert_eq!(wire.nodes[0].kind, "ts.divider");
    assert_eq!(wire.nodes[0].key.as_deref(), Some("rule"));
    assert!(wire.nodes[0].props.is_empty());
    assert!(wire.nodes[0].children.is_empty());
    assert!(wire.props.is_empty());
}

#[test]
fn encode_puts_children_after_their_parent() {
    let wire = encode(
        ui::vstack()
            .child(ui::text("a"))
            .child(ui::hstack().child(ui::text("b")).child(ui::text("c")))
            .child(ui::text("d")),
    );
    let kinds: Vec<&str> = wire.nodes.iter().map(|node| node.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "ts.stack", "ts.text", "ts.stack", "ts.text", "ts.text", "ts.text"
        ]
    );
    assert_eq!(wire.nodes[0].children, [1, 2, 5]);
    assert_eq!(wire.nodes[2].children, [3, 4]);
    for (index, node) in wire.nodes.iter().enumerate() {
        for child in &node.children {
            assert!(
                *child as usize > index,
                "node {index} references {child}, which is not after it"
            );
        }
    }
}

#[test]
fn a_stack_writes_axis_gap_and_alignment() {
    let wire = encode(ui::hstack().gap(Gap::Large).align(ui::Align::End));
    let node = &wire.nodes[0];
    assert_eq!(node.kind, "ts.stack");
    assert_eq!(prop(node, "axis"), Some(&text("horizontal")));
    assert_eq!(prop(node, "gap"), Some(&text("large")));
    assert_eq!(prop(node, "align"), Some(&text("end")));
    let wire = encode(ui::vstack());
    assert_eq!(prop(&wire.nodes[0], "axis"), Some(&text("vertical")));
    assert_eq!(prop(&wire.nodes[0], "gap"), Some(&text("small")));
    assert_eq!(prop(&wire.nodes[0], "align"), Some(&text("start")));
}

#[test]
fn a_text_writes_its_content_style_tone_highlights_and_line_limit() {
    let wire = encode(
        ui::text("hello")
            .title()
            .danger()
            .highlights(vec![0, 3])
            .max_lines(2),
    );
    let node = &wire.nodes[0];
    assert_eq!(node.kind, "ts.text");
    assert_eq!(prop(node, "text"), Some(&text("hello")));
    assert_eq!(prop(node, "style"), Some(&text("title")));
    assert_eq!(prop(node, "tone"), Some(&text("danger")));
    assert_eq!(prop(node, "highlights"), Some(&Value::Ints(vec![0, 3])));
    assert_eq!(prop(node, "max-lines"), Some(&Value::Int(2)));
}

#[test]
fn defaults_are_written_out_except_optional_properties() {
    let wire = encode(ui::text("x"));
    let node = &wire.nodes[0];
    assert_eq!(prop(node, "style"), Some(&text("body")));
    assert_eq!(prop(node, "tone"), Some(&text("normal")));
    assert_eq!(prop(node, "highlights"), None);
    assert_eq!(prop(node, "max-lines"), None);
}

#[test]
fn every_text_style_and_tone_has_a_wire_name() {
    let styles = [
        (ui::text("a").body(), "body"),
        (ui::text("a").caption(), "caption"),
        (ui::text("a").title(), "title"),
        (ui::text("a").display(), "display"),
        (ui::text("a").mono(), "mono"),
    ];
    for (builder, name) in styles {
        assert_eq!(prop(&encode(builder).nodes[0], "style"), Some(&text(name)));
    }
    let tones = [
        (ui::text("a"), "normal"),
        (ui::text("a").muted(), "muted"),
        (ui::text("a").accent(), "accent"),
        (ui::text("a").success(), "success"),
        (ui::text("a").warning(), "warning"),
        (ui::text("a").danger(), "danger"),
    ];
    for (builder, name) in tones {
        assert_eq!(prop(&encode(builder).nodes[0], "tone"), Some(&text(name)));
    }
}

#[test]
fn an_icon_writes_its_kind_value_size_and_tone() {
    let icons = [
        (Icon::HeroIcon("heroicons:bolt".into()), "hero-icon"),
        (Icon::DataUrl("data:image/png;base64,AA".into()), "data-url"),
        (Icon::AssetIcon("assets/a.png".into()), "asset-icon"),
        (Icon::Emoji("x".into()), "emoji"),
        (Icon::AppIcon("com.apple.Safari".into()), "app-icon"),
    ];
    for (icon, kind) in icons {
        let value = match &icon {
            Icon::HeroIcon(v)
            | Icon::DataUrl(v)
            | Icon::AssetIcon(v)
            | Icon::Emoji(v)
            | Icon::AppIcon(v) => v.clone(),
        };
        let wire = encode(ui::icon(icon).small().warning());
        let node = &wire.nodes[0];
        assert_eq!(node.kind, "ts.icon");
        assert_eq!(prop(node, "icon-kind"), Some(&text(kind)));
        assert_eq!(prop(node, "icon"), Some(&Value::Text(value)));
        assert_eq!(prop(node, "size"), Some(&text("small")));
        assert_eq!(prop(node, "tone"), Some(&text("warning")));
    }
    let regular = encode(ui::icon(Icon::Emoji("x".into())));
    assert_eq!(prop(&regular.nodes[0], "size"), Some(&text("regular")));
}

#[test]
fn badge_progress_and_time_write_their_fields() {
    let badge = encode(ui::badge("New").success());
    assert_eq!(badge.nodes[0].kind, "ts.badge");
    assert_eq!(prop(&badge.nodes[0], "label"), Some(&text("New")));
    assert_eq!(prop(&badge.nodes[0], "tone"), Some(&text("success")));

    let bar = encode(ui::progress("Disk").fraction(0.5));
    assert_eq!(bar.nodes[0].kind, "ts.progress");
    assert_eq!(prop(&bar.nodes[0], "label"), Some(&text("Disk")));
    assert_eq!(prop(&bar.nodes[0], "fraction"), Some(&Value::Float(0.5)));
    let indeterminate = encode(ui::progress("Wait"));
    assert_eq!(prop(&indeterminate.nodes[0], "fraction"), None);

    let time = encode(ui::time(-5).date_time());
    assert_eq!(time.nodes[0].kind, "ts.time");
    assert_eq!(prop(&time.nodes[0], "unix-seconds"), Some(&Value::Int(-5)));
    assert_eq!(prop(&time.nodes[0], "style"), Some(&text("date-time")));
    for (builder, name) in [(ui::time(0), "relative"), (ui::time(0).date(), "date")] {
        assert_eq!(prop(&encode(builder).nodes[0], "style"), Some(&text(name)));
    }
}

#[test]
fn facts_write_parallel_labels_kinds_and_values() {
    let wire = encode(ui::facts([
        ("Name", FactValue::from("Ada")),
        ("Seen", FactValue::from(ui::time(42).date_time())),
    ]));
    let node = &wire.nodes[0];
    assert_eq!(node.kind, "ts.facts");
    assert_eq!(
        prop(node, "labels"),
        Some(&Value::Texts(vec!["Name".into(), "Seen".into()]))
    );
    assert_eq!(
        prop(node, "kinds"),
        Some(&Value::Texts(vec!["text".into(), "date-time".into()]))
    );
    assert_eq!(
        prop(node, "values"),
        Some(&Value::Texts(vec!["Ada".into(), "42".into()]))
    );
}

#[test]
fn an_inline_is_the_root_with_title_score_slots_and_one_content_child() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", 1u8)
        .copy(Action::labeled("Copy value", 2u8))
        .delete(3u8)
        .scored(1000);
    let wire = inline
        .encode_with(|message| Ok(format!("msg-{message}")))
        .expect("every message encodes");

    let root = &wire.nodes[0];
    assert_eq!(root.kind, "ts.inline");
    assert_eq!(root.key.as_deref(), Some("result"));
    assert_eq!(prop(root, "title"), Some(&text("4")));
    assert_eq!(prop(root, "score"), Some(&Value::Int(1000)));
    assert_eq!(
        prop(root, "action.primary.label"),
        Some(&text("Copy to Clipboard"))
    );
    assert_eq!(prop(root, "action.primary.command"), Some(&text("msg-1")));
    assert_eq!(prop(root, "action.copy.label"), Some(&text("Copy value")));
    assert_eq!(prop(root, "action.copy.command"), Some(&text("msg-2")));
    assert_eq!(
        prop(root, "action.delete.label"),
        None,
        "a default label is absent"
    );
    assert_eq!(prop(root, "action.delete.command"), Some(&text("msg-3")));
    assert_eq!(prop(root, "action.secondary.command"), None);
    assert_eq!(root.children, [1]);
    assert_eq!(wire.nodes[1].kind, "ts.stack");
    assert_eq!(wire.nodes.len(), 4);
}

#[test]
fn an_unscored_inline_has_no_score_property() {
    let wire = ui::inline::<u8>("k", "t", ui::text("x"))
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes");
    assert_eq!(prop(&wire.nodes[0], "score"), None);
}

#[test]
fn a_message_that_fails_to_encode_names_the_slot() {
    let inline = ui::inline("k", "t", ui::text("x"))
        .primary("Go", 1u8)
        .open_settings(2u8)
        .scored(1);
    let error = inline
        .encode_with(|message| {
            if *message == 2 {
                Err("too large".to_owned())
            } else {
                Ok(message.to_string())
            }
        })
        .expect_err("the second slot fails");
    assert_eq!(error.slot, crate::Slot::OpenSettings);
    assert_eq!(error.reason, "too large");
    assert_eq!(
        error.to_string(),
        "the open-settings action does not encode: too large"
    );
}

#[test]
fn the_dump_shows_nodes_indented_with_keys_and_properties() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", 1u8)
        .scored(1000);
    let wire = inline
        .encode_with(|m| Ok(format!("copy:{m}")))
        .expect("encodes");
    let expected = "\
ts.inline #result title=\"4\" score=1000 action.primary.label=\"Copy to Clipboard\" action.primary.command=\"copy:1\"
  ts.stack axis=\"vertical\" gap=\"medium\" align=\"start\"
    ts.text text=\"4\" style=\"display\" tone=\"normal\"
    ts.text text=\"2+2\" style=\"caption\" tone=\"muted\"
";
    assert_eq!(model::dump(&wire), expected);
}

#[test]
fn the_dump_writes_every_value_kind() {
    let wire = WireTree {
        nodes: vec![WireNode {
            kind: "ts.x".into(),
            key: None,
            props: vec![
                Prop::new("flag", Value::Flag(true)),
                Prop::new("float", Value::Float(1.5)),
                Prop::new("nodes", Value::Nodes(vec![1, 2])),
                Prop::new("texts", Value::Texts(vec!["a".into(), "b".into()])),
                Prop::new("ints", Value::Ints(vec![1, -2])),
                Prop::new("floats", Value::Floats(vec![0.5])),
                Prop::new("data", Value::Data(vec![1, 2, 3])),
            ],
            children: vec![],
        }],
        props: vec![Prop::new("level", Value::Int(1))],
    };
    assert_eq!(
        model::dump(&wire),
        "tree level=1\nts.x flag=true float=1.5 nodes=[1, 2] texts=[\"a\", \"b\"] ints=[1, -2] floats=[0.5] data=<3 bytes>\n"
    );
}

#[test]
fn the_dump_survives_a_malformed_table() {
    let wire = WireTree {
        nodes: vec![WireNode {
            kind: "ts.stack".into(),
            key: None,
            props: vec![],
            children: vec![0, 9],
        }],
        props: vec![],
    };
    let dump = model::dump(&wire);
    assert!(dump.contains("ts.stack"), "{dump}");
    assert!(dump.contains("<repeated node 0>"), "{dump}");
    assert!(dump.contains("<missing node 9>"), "{dump}");

    let no_root = WireTree {
        nodes: vec![],
        props: vec![],
    };
    assert_eq!(model::dump(&no_root), "<missing node 0>\n");
}

// ---- catalog ----------------------------------------------

#[test]
fn a_catalog_is_a_results_table_of_items_without_a_score() {
    let entries = vec![
        ui::item("greet", "Say Hello")
            .subtitle("Hello World WASM gadget")
            .icon(Icon::HeroIcon("hand-raised".into()))
            .keywords(["hello", "greet"])
            .primary("Run", 1u8)
            .copy(2u8),
        ui::item("quit", "Quit"),
    ];
    let encoded = model::encode_catalog(&entries, |message| Ok(format!("msg-{message}")));

    assert!(encoded.dropped.is_empty());
    let wire = &encoded.tree;
    assert_eq!(wire.nodes[0].kind, "ts.results");
    assert_eq!(wire.nodes[0].children, [1, 2]);
    let greet = &wire.nodes[1];
    assert_eq!(greet.kind, "ts.item");
    assert_eq!(greet.key.as_deref(), Some("greet"));
    assert_eq!(prop(greet, "title"), Some(&text("Say Hello")));
    assert_eq!(
        prop(greet, "subtitle"),
        Some(&text("Hello World WASM gadget"))
    );
    assert_eq!(prop(greet, "icon-kind"), Some(&text("hero-icon")));
    assert_eq!(prop(greet, "icon"), Some(&text("hand-raised")));
    assert_eq!(
        prop(greet, "keywords"),
        Some(&Value::Texts(vec!["hello".into(), "greet".into()]))
    );
    assert_eq!(prop(greet, "action.primary.label"), Some(&text("Run")));
    assert_eq!(prop(greet, "action.primary.command"), Some(&text("msg-1")));
    assert_eq!(prop(greet, "action.copy.command"), Some(&text("msg-2")));
    for node in &wire.nodes[1..] {
        assert_eq!(prop(node, "score"), None, "{:?} has a score", node.key);
    }
    assert_eq!(wire.nodes[2].key.as_deref(), Some("quit"));
}

#[test]
fn a_catalog_entry_whose_message_fails_is_dropped_and_the_others_stay() {
    let entries = vec![
        ui::item("bad", "Bad").primary("Go", 1u8),
        ui::item("good", "Good").primary("Go", 2u8),
    ];
    let encoded = model::encode_catalog(&entries, |message| {
        if *message == 1 {
            Err("too large".to_owned())
        } else {
            Ok(message.to_string())
        }
    });

    assert_eq!(encoded.dropped.len(), 1);
    assert_eq!(encoded.dropped[0].key, "bad");
    assert_eq!(encoded.dropped[0].error.slot, crate::Slot::Primary);
    assert_eq!(encoded.tree.nodes[0].children, [1]);
    assert_eq!(encoded.tree.nodes[1].key.as_deref(), Some("good"));
}

#[test]
fn an_empty_catalog_is_a_results_root_alone() {
    let encoded = model::encode_catalog::<u8>(&[], |_| unreachable!("no entries"));
    assert_eq!(encoded.tree.nodes.len(), 1);
    assert_eq!(encoded.tree.nodes[0].kind, "ts.results");
    assert!(encoded.tree.nodes[0].children.is_empty());
}

#[test]
fn a_catalog_entry_encodes_like_its_row_but_for_the_score() {
    let entry = || {
        ui::item("k", "Title")
            .subtitle("Sub")
            .title_highlights(vec![0])
            .icon(Icon::Emoji("x".into()))
            .keywords(["a"])
            .primary("Go", 1u8)
    };
    let catalog = model::encode_catalog(&[entry()], |m| Ok(m.to_string())).tree;
    let mut rows = model::encode_results(&[entry().scored(7)], |m| Ok(m.to_string())).tree;
    rows.nodes[1].props.retain(|prop| prop.name != "score");
    assert_eq!(catalog, rows);
}

/// A tree names no root: the first node of the table is the root.
#[test]
fn a_tree_has_no_root_field() {
    let wire = WireTree {
        nodes: vec![WireNode {
            kind: "ts.stack".into(),
            key: None,
            props: vec![],
            children: vec![],
        }],
        props: vec![],
    };
    assert_eq!(model::dump(&wire), "ts.stack\n");
}
