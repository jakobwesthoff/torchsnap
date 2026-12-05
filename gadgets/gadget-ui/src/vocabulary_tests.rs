// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeps `vocabulary.json` and the decoder's table equal, and the
//! builders inside the table.

use serde_json::{Value as Json, json};

use crate::ui::{self, FactValue};
use crate::vocabulary::{COMMON_PROPS, HOST_LEVEL, KINDS, KindDef, PropDef};
use crate::{Action, Icon, Never, Value};

const FILE: &str = include_str!("../vocabulary.json");

fn compare_prop(from_file: &Json, table: &PropDef, at: &str) -> Result<(), String> {
    let expected = json!({
        "name": table.name,
        "type": table.ty.name(),
        "required": table.required,
        "default": table.default,
        "values": table.values,
        "class": table.class.name(),
        "since": table.since,
    });
    if *from_file == expected {
        Ok(())
    } else {
        Err(format!("{at}: file has {from_file}, table has {expected}"))
    }
}

fn compare_props(from_file: &Json, table: &[PropDef], at: &str) -> Result<(), String> {
    let listed = from_file.as_array().ok_or(format!("{at}: not a list"))?;
    if listed.len() != table.len() {
        return Err(format!(
            "{at}: file lists {} properties, table {}",
            listed.len(),
            table.len()
        ));
    }
    for (file, table) in listed.iter().zip(table) {
        compare_prop(file, table, &format!("{at}/{}", table.name))?;
    }
    Ok(())
}

fn compare(file: &Json, kinds: &[KindDef], common: &[PropDef]) -> Result<(), String> {
    if file["level"] != json!(HOST_LEVEL) {
        return Err("the level differs".into());
    }
    compare_props(&file["common"], common, "common")?;
    let listed = file["kinds"].as_array().ok_or("kinds: not a list")?;
    if listed.len() != kinds.len() {
        return Err(format!(
            "file lists {} kinds, table {}",
            listed.len(),
            kinds.len()
        ));
    }
    for (file, table) in listed.iter().zip(kinds) {
        if file["kind"] != json!(table.kind) || file["since"] != json!(table.since) {
            return Err(format!("{}: kind or since differs", table.kind));
        }
        compare_props(&file["props"], table.props, table.kind)?;
    }
    Ok(())
}

fn file() -> Json {
    serde_json::from_str(FILE).expect("vocabulary.json is valid JSON")
}

#[test]
fn the_file_and_the_table_agree_entry_by_entry() {
    compare(&file(), KINDS, COMMON_PROPS).unwrap_or_else(|why| panic!("{why}"));
}

#[test]
fn a_drifted_file_fails_the_comparison() {
    let mut changed_default = file();
    changed_default["kinds"][0]["props"][1]["default"] = json!("large");
    assert!(compare(&changed_default, KINDS, COMMON_PROPS).is_err());

    let mut missing_prop = file();
    let text = KINDS
        .iter()
        .position(|def| def.kind == "ts.text")
        .expect("the table lists ts.text");
    missing_prop["kinds"][text]["props"]
        .as_array_mut()
        .expect("a list")
        .pop();
    assert!(compare(&missing_prop, KINDS, COMMON_PROPS).is_err());

    let mut extra_kind = file();
    extra_kind["kinds"]
        .as_array_mut()
        .expect("a list")
        .push(json!({"kind": "ts.sparkline", "since": 1, "props": []}));
    assert!(compare(&extra_kind, KINDS, COMMON_PROPS).is_err());

    let mut level = file();
    level["level"] = json!(2);
    assert!(compare(&level, KINDS, COMMON_PROPS).is_err());

    let mut common = file();
    common["common"][0]["class"] = json!("must-understand");
    assert!(compare(&common, KINDS, COMMON_PROPS).is_err());
}

#[test]
fn builders_write_the_defaults_the_table_lists() {
    let defaults: Vec<ui::Node<Never>> = vec![
        ui::vstack().into(),
        ui::text("x").into(),
        ui::icon(Icon::Emoji("x".into())).into(),
        ui::badge("x").into(),
        ui::time(0).into(),
    ];
    for node in defaults {
        let wire = node.encode();
        let encoded = &wire.nodes[0];
        let def = KINDS
            .iter()
            .find(|def| def.kind == encoded.kind)
            .unwrap_or_else(|| panic!("{} is not in the table", encoded.kind));
        for prop in def.props.iter().filter(|prop| prop.default.is_some()) {
            let written = encoded
                .props
                .iter()
                .find(|written| written.name == prop.name);
            if let Some(written) = written {
                assert_eq!(
                    written.value,
                    Value::Text(prop.default.expect("filtered").into()),
                    "{} {}",
                    def.kind,
                    prop.name
                );
            }
        }
    }
}

#[test]
fn every_kind_of_the_table_has_a_builder_and_every_encoded_property_is_listed() {
    let all: ui::Node<Never> = ui::vstack()
        .child(ui::divider())
        .child(ui::spacer())
        .child(ui::text("x").highlights(vec![0]).max_lines(1))
        .child(ui::icon(Icon::Emoji("x".into())))
        .child(ui::badge("x"))
        .child(ui::facts([("a", FactValue::from("b"))]))
        .child(ui::progress("x").fraction(0.5))
        .child(ui::time(0))
        .into();
    let mut wire = all.encode();
    let inline = ui::inline::<Never>("k", "t", ui::text("x")).scored(1);
    wire.nodes.extend(
        inline
            .encode_with(|_| unreachable!("no actions"))
            .expect("encodes")
            .nodes,
    );
    let rows = [ui::item::<Never>("k", "t").scored(1)];
    wire.nodes.extend(
        ui::encode_results(&rows, |_| unreachable!("no actions"))
            .tree
            .nodes,
    );
    // A view with every node and property only a view has.
    let destructive = || Action::new("m").destructive();
    let item = ui::item("k", "t")
        .accessory(ui::Accessory::text("x"))
        .primary("Go", "m")
        .secondary("More", "m")
        .copy(destructive())
        .reveal(destructive())
        .delete(destructive())
        .open_settings(destructive());
    let inline = ui::inline("i", "t", ui::text("x"))
        .primary("Go", "m")
        .copy(destructive());
    let view: ui::Node<&str> = ui::vstack()
        .child(inline)
        .child(ui::status("x"))
        .child(
            ui::list("l")
                .filter_matcher()
                .initial("k")
                .loading(true)
                .section("s", &[()], |_| "k", |_| item.clone())
                .empty(
                    ui::empty("e")
                        .description("d")
                        .icon(Icon::Emoji("x".into()))
                        .action("Go", "m"),
                ),
        )
        .into();
    // A split with a detail, a grid with a cell, and the content kinds of
    // panes.
    let panes: ui::Node<&str> = ui::split(
        ui::Share::Half,
        ui::grid("g", ui::CellSize::Small, ui::Aspect::Square)
            .item(ui::item("c", "C").cell(ui::Cell::icon(Icon::Emoji("x".into())))),
        ui::detail(
            "c",
            ui::vstack()
                .child(ui::scroll("s", ui::code("x").wrap(true)))
                .child(ui::markdown("x"))
                .child(ui::group("g").child(ui::text("x")))
                .child(
                    ui::image(ui::ImageRef::asset("a.png"), ui::Alt::text("a"))
                        .fit(ui::ImageFit::Cover),
                )
                .child(ui::image(ui::ImageRef::key("k"), ui::Alt::decorative())),
        ),
    )
    .into();
    wire.nodes.extend(
        panes
            .encode_with(|message| Ok(message.to_string()))
            .expect("encodes")
            .nodes,
    );
    wire.nodes.extend(
        view.encode_with(|message| Ok(message.to_string()))
            .expect("encodes")
            .nodes,
    );
    for def in KINDS {
        assert!(
            wire.nodes.iter().any(|node| node.kind == def.kind),
            "no builder writes {}",
            def.kind
        );
    }
    for node in &wire.nodes {
        let def = KINDS
            .iter()
            .find(|def| def.kind == node.kind)
            .unwrap_or_else(|| panic!("{} is not in the table", node.kind));
        for prop in &node.props {
            assert!(
                def.props.iter().any(|listed| listed.name == prop.name),
                "{} writes {}, which the table does not list",
                node.kind,
                prop.name
            );
        }
    }
}
