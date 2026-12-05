// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeps `vocabulary.json` and the decoder's table equal, and the
//! builders inside the table.

use serde_json::{Value as Json, json};

use crate::model;
use crate::vocabulary::{COMMON_PROPS, HOST_LEVEL, KINDS, KindDef, PropDef};
use torchsnap_gadget_ui::ui::{self, FactValue};
use torchsnap_gadget_ui::{Action, Icon, Never, Value};

use crate::report::{DiagnosticKind, RefusalKind};

impl RefusalKind {
    /// Every rule of this kind, in the order of the enum. The `id` match
    /// of this impl names each variant, so a variant added without an arm does not
    /// compile; the test `the_rules_of_the_file_are_the_reports` fails
    /// until the new variant is listed here too.
    pub(crate) const ALL: &[RefusalKind] = &[
        Self::EmptyTable,
        Self::TooManyNodes,
        Self::TooMuchText,
        Self::KeyTooLong,
        Self::KindTooLong,
        Self::TooManyProperties,
        Self::ListTooLong,
        Self::TooManyListElements,
        Self::DataNotSupported,
        Self::TreePropertyHoldsNodes,
        Self::IndexOutOfRange,
        Self::SharedReference,
        Self::BackwardReference,
        Self::Orphan,
        Self::TooDeep,
        Self::RootUnusable,
        Self::RequiredNodeUnusable,
        Self::WrongRoot,
        Self::BlankTitle,
        Self::MissingKey,
        Self::InlineContent,
        Self::LaterStep,
        Self::MisplacedKind,
        Self::ActionInContent,
        Self::ActionTooLarge,
        Self::ActionNotEncodable,
        Self::MissingLabel,
        Self::SectionTable,
        Self::Window,
        Self::MissingAlt,
    ];

    /// The name the vocabulary's rule list gives the rule.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::EmptyTable => "refusal/empty-table",
            Self::TooManyNodes => "refusal/too-many-nodes",
            Self::TooMuchText => "refusal/too-much-text",
            Self::KeyTooLong => "refusal/key-too-long",
            Self::KindTooLong => "refusal/kind-too-long",
            Self::TooManyProperties => "refusal/too-many-properties",
            Self::ListTooLong => "refusal/list-too-long",
            Self::TooManyListElements => "refusal/too-many-list-elements",
            Self::DataNotSupported => "refusal/data-not-supported",
            Self::TreePropertyHoldsNodes => "refusal/tree-property-holds-nodes",
            Self::IndexOutOfRange => "refusal/index-out-of-range",
            Self::SharedReference => "refusal/shared-reference",
            Self::BackwardReference => "refusal/backward-reference",
            Self::Orphan => "refusal/orphan",
            Self::TooDeep => "refusal/too-deep",
            Self::RootUnusable => "refusal/root-unusable",
            Self::RequiredNodeUnusable => "refusal/required-node-unusable",
            Self::WrongRoot => "refusal/wrong-root",
            Self::BlankTitle => "refusal/blank-title",
            Self::MissingKey => "refusal/missing-key",
            Self::InlineContent => "refusal/inline-content",
            Self::LaterStep => "refusal/later-step",
            Self::MisplacedKind => "refusal/misplaced-kind",
            Self::ActionInContent => "refusal/action-in-content",
            Self::ActionTooLarge => "refusal/action-too-large",
            Self::ActionNotEncodable => "refusal/action-not-encodable",
            Self::MissingLabel => "refusal/missing-label",
            Self::SectionTable => "refusal/section-table",
            Self::Window => "refusal/window",
            Self::MissingAlt => "refusal/missing-alt",
        }
    }

    /// What the validator does about a broken rule: `refuse` the tree,
    /// `repair` it and report, or only `notice` for an author.
    pub(crate) fn outcome(self) -> &'static str {
        match self {
            Self::EmptyTable => "refuse",
            Self::TooManyNodes => "refuse",
            Self::TooMuchText => "refuse",
            Self::KeyTooLong => "refuse",
            Self::KindTooLong => "refuse",
            Self::TooManyProperties => "refuse",
            Self::ListTooLong => "refuse",
            Self::TooManyListElements => "refuse",
            Self::DataNotSupported => "refuse",
            Self::TreePropertyHoldsNodes => "refuse",
            Self::IndexOutOfRange => "refuse",
            Self::SharedReference => "refuse",
            Self::BackwardReference => "refuse",
            Self::Orphan => "refuse",
            Self::TooDeep => "refuse",
            Self::RootUnusable => "refuse",
            Self::RequiredNodeUnusable => "refuse",
            Self::WrongRoot => "refuse",
            Self::BlankTitle => "refuse",
            Self::MissingKey => "refuse",
            Self::InlineContent => "refuse",
            Self::LaterStep => "refuse",
            Self::MisplacedKind => "refuse",
            Self::ActionInContent => "refuse",
            Self::ActionTooLarge => "refuse",
            Self::ActionNotEncodable => "refuse",
            Self::MissingLabel => "refuse",
            Self::SectionTable => "refuse",
            Self::Window => "refuse",
            Self::MissingAlt => "refuse",
        }
    }
}

impl DiagnosticKind {
    /// Every rule of this kind, in the order of the enum. The `id` match
    /// of this impl names each variant, so a variant added without an arm does not
    /// compile; the test `the_rules_of_the_file_are_the_reports` fails
    /// until the new variant is listed here too.
    pub(crate) const ALL: &[DiagnosticKind] = &[
        Self::UnknownProperty,
        Self::WrongPropertyType,
        Self::BadPropertyValue,
        Self::DuplicateProperty,
        Self::MissingProperty,
        Self::UnknownKind,
        Self::UnusableKind,
        Self::KeyRejected,
        Self::DuplicateKey,
        Self::ChildrenCut,
        Self::TextCut,
        Self::HighlightsDropped,
        Self::FractionClamped,
        Self::TimeOutOfRange,
        Self::FactsMismatch,
        Self::FactsCut,
        Self::MisplacedKind,
        Self::ActionTooLarge,
        Self::TallerThanFrame,
        Self::ViewOnly,
        Self::EmptySection,
        Self::SectionsMerged,
        Self::EmptyGroup,
        Self::UnlabelledIcon,
        Self::TallAboveSplit,
        Self::StateKeyTaken,
        Self::UnkeyedState,
        Self::ImagesCut,
        Self::CrowdedWindow,
    ];

    /// The name the vocabulary's rule list gives the rule.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::UnknownProperty => "diagnostic/unknown-property",
            Self::WrongPropertyType => "diagnostic/wrong-property-type",
            Self::BadPropertyValue => "diagnostic/bad-property-value",
            Self::DuplicateProperty => "diagnostic/duplicate-property",
            Self::MissingProperty => "diagnostic/missing-property",
            Self::UnknownKind => "diagnostic/unknown-kind",
            Self::UnusableKind => "diagnostic/unusable-kind",
            Self::KeyRejected => "diagnostic/key-rejected",
            Self::DuplicateKey => "diagnostic/duplicate-key",
            Self::ChildrenCut => "diagnostic/children-cut",
            Self::TextCut => "diagnostic/text-cut",
            Self::HighlightsDropped => "diagnostic/highlights-dropped",
            Self::FractionClamped => "diagnostic/fraction-clamped",
            Self::TimeOutOfRange => "diagnostic/time-out-of-range",
            Self::FactsMismatch => "diagnostic/facts-mismatch",
            Self::FactsCut => "diagnostic/facts-cut",
            Self::MisplacedKind => "diagnostic/misplaced-kind",
            Self::ActionTooLarge => "diagnostic/action-too-large",
            Self::TallerThanFrame => "diagnostic/taller-than-frame",
            Self::ViewOnly => "diagnostic/view-only",
            Self::EmptySection => "diagnostic/empty-section",
            Self::SectionsMerged => "diagnostic/sections-merged",
            Self::EmptyGroup => "diagnostic/empty-group",
            Self::UnlabelledIcon => "diagnostic/unlabelled-icon",
            Self::TallAboveSplit => "diagnostic/tall-above-split",
            Self::StateKeyTaken => "diagnostic/state-key-taken",
            Self::UnkeyedState => "diagnostic/unkeyed-state",
            Self::ImagesCut => "diagnostic/images-cut",
            Self::CrowdedWindow => "diagnostic/crowded-window",
        }
    }

    /// What the validator does about a broken rule: `refuse` the tree,
    /// `repair` it and report, or only `notice` for an author.
    pub(crate) fn outcome(self) -> &'static str {
        match self {
            Self::UnknownProperty => "repair",
            Self::WrongPropertyType => "repair",
            Self::BadPropertyValue => "repair",
            Self::DuplicateProperty => "repair",
            Self::MissingProperty => "repair",
            Self::UnknownKind => "repair",
            Self::UnusableKind => "repair",
            Self::KeyRejected => "repair",
            Self::DuplicateKey => "repair",
            Self::ChildrenCut => "repair",
            Self::TextCut => "repair",
            Self::HighlightsDropped => "repair",
            Self::FractionClamped => "repair",
            Self::TimeOutOfRange => "repair",
            Self::FactsMismatch => "repair",
            Self::FactsCut => "repair",
            Self::MisplacedKind => "repair",
            Self::ActionTooLarge => "repair",
            Self::TallerThanFrame => "repair",
            Self::ViewOnly => "repair",
            Self::EmptySection => "repair",
            Self::SectionsMerged => "repair",
            Self::EmptyGroup => "repair",
            Self::UnlabelledIcon => "notice",
            Self::TallAboveSplit => "notice",
            Self::StateKeyTaken => "repair",
            Self::UnkeyedState => "notice",
            Self::ImagesCut => "repair",
            Self::CrowdedWindow => "repair",
        }
    }
}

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
        model::encode_results(&rows, |_| unreachable!("no actions"))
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

// ----- records, extensions, rules ------------------------------------------

#[test]
fn the_records_of_the_file_are_the_table() {
    use crate::vocabulary::RECORDS;
    let expected: Vec<Json> = RECORDS
        .iter()
        .map(|record| {
            json!({
                "record": record.record,
                "props": record.props.iter().map(|prop| json!({
                    "name": prop.name,
                    "type": prop.ty.name(),
                    "since": prop.since,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    assert_eq!(file()["records"], json!(expected));
}

#[test]
fn the_extensions_of_the_file_are_the_table() {
    use crate::vocabulary::EXTENSIONS;
    let expected: Vec<Json> = EXTENSIONS
        .iter()
        .map(|extension| json!({ "kind": extension.kind, "since": extension.since }))
        .collect();
    assert_eq!(file()["extensions"], json!(expected));
}

/// The records of both WIT packages that end in `props`, found by reading
/// them: a record added there is added to the table too, or this test names
/// it. A record is read wherever its line stands and whatever its
/// indentation, its body up to the brace that closes it.
#[test]
fn every_wit_record_that_ends_in_props_is_registered() {
    use crate::vocabulary::RECORDS;
    let gadget = include_str!("../../gadget-sdk/wit/torchsnap-gadget.wit");
    let host = include_str!("../../gadget-sdk/wit/deps/host/host.wit");
    let mut found: Vec<&str> = Vec::new();
    for wit in [gadget, host] {
        let mut lines = wit.lines();
        while let Some(line) = lines.next() {
            let Some(name) = line
                .trim()
                .strip_prefix("record ")
                .and_then(|rest| rest.strip_suffix(" {"))
            else {
                continue;
            };
            let mut ends_in_props = false;
            for body in lines.by_ref() {
                let body = body.trim();
                if body == "}" {
                    break;
                }
                if body.trim_end_matches(',') == "props: list<prop>" {
                    ends_in_props = true;
                }
            }
            if ends_in_props && name != "node" {
                found.push(name);
            }
        }
    }
    let mut registered: Vec<&str> = RECORDS.iter().map(|record| record.record).collect();
    found.sort_unstable();
    registered.sort_unstable();
    assert_eq!(registered, found);
}

/// The unit variants of `enum_name` in `report.rs`, counted from the text.
/// It only checks that the list of rules names every variant: the ids come
/// from the exhaustive `id` match of the enum.
fn variants_in_the_source(enum_name: &str) -> usize {
    let source = include_str!("report.rs");
    let start = source
        .find(&format!("pub enum {enum_name} {{"))
        .unwrap_or_else(|| panic!("report.rs has {enum_name}"));
    let body = &source[start..];
    let body = &body[..body.find("\n}\n").expect("the enum ends")];
    body.lines()
        .filter(|line| line.starts_with("    ") && !line.starts_with("     "))
        .filter(|line| {
            line.trim_start()
                .starts_with(|c: char| c.is_ascii_uppercase())
        })
        .count()
}

#[test]
fn the_rules_of_the_file_are_the_refusals_and_repairs_of_the_reports() {
    assert_eq!(
        variants_in_the_source("RefusalKind"),
        RefusalKind::ALL.len()
    );
    assert_eq!(
        variants_in_the_source("DiagnosticKind"),
        DiagnosticKind::ALL.len()
    );
    let mut expected: Vec<Json> = Vec::new();
    for kind in RefusalKind::ALL {
        expected.push(json!({ "id": kind.id(), "outcome": kind.outcome() }));
    }
    for kind in DiagnosticKind::ALL {
        expected.push(json!({ "id": kind.id(), "outcome": kind.outcome() }));
    }
    let mut ids: Vec<&str> = expected
        .iter()
        .map(|rule| rule["id"].as_str().expect("an id"))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), expected.len(), "rule ids are unique");
    assert_eq!(file()["rules"], json!(expected));
}

// ----- the public table of levels ------------------------------------------

/// The table of `vocabulary.json` as the page `vocabulary-levels.md`
/// shows it.
fn levels_table(file: &Json) -> String {
    let mut out = String::new();
    out.push_str("# Vocabulary levels\n\n");
    out.push_str(
        "Generated from `vocabulary.json` by the test \
         `the_public_levels_table_matches_the_vocabulary`; run it with \
         `UPDATE_LEVELS_TABLE=1` to write this file.\n\n",
    );
    out.push_str(&format!("Level {}.\n\n", file["level"]));
    out.push_str("## Properties every kind accepts\n\n");
    out.push_str("| Property | Type | Class | Since |\n|---|---|---|---|\n");
    for prop in file["common"].as_array().expect("common") {
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            prop["name"].as_str().expect("a name"),
            prop["type"].as_str().expect("a type"),
            prop["class"].as_str().expect("a class"),
            prop["since"]
        ));
    }
    out.push_str("\n## Kinds\n\n");
    out.push_str(
        "| Kind | Since | Stands in | Most per tree | Needs a key | Children | When broken |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for kind in file["kinds"].as_array().expect("kinds") {
        let placement = &kind["placement"];
        let contexts: Vec<&str> = placement["contexts"]
            .as_array()
            .expect("contexts")
            .iter()
            .map(|context| context.as_str().expect("a context"))
            .collect();
        let count = |value: &Json| {
            value
                .as_u64()
                .map_or_else(|| "any".to_owned(), |number| number.to_string())
        };
        let broken: Vec<String> = placement["outcomes"]
            .as_object()
            .expect("outcomes")
            .iter()
            .filter_map(|(column, outcome)| Some(format!("{column}: {}", outcome.as_str()?)))
            .collect();
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} to {} | {} |\n",
            kind["kind"].as_str().expect("a kind"),
            kind["since"],
            contexts.join(", "),
            count(&placement["max-per-tree"]),
            if placement["needs-key"] == json!(true) {
                "yes"
            } else {
                "no"
            },
            placement["children"]["min"],
            count(&placement["children"]["max"]),
            broken.join(", "),
        ));
    }
    for kind in file["kinds"].as_array().expect("kinds") {
        let props = kind["props"].as_array().expect("props");
        if props.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "\n### `{}`\n\n",
            kind["kind"].as_str().expect("a kind")
        ));
        out.push_str("| Property | Type | Required | Default | Values | Class | Since |\n");
        out.push_str("|---|---|---|---|---|---|---|\n");
        for prop in props {
            let values: Vec<&str> = prop["values"]
                .as_array()
                .expect("values")
                .iter()
                .map(|value| value.as_str().expect("a value"))
                .collect();
            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | {} | {} |\n",
                prop["name"].as_str().expect("a name"),
                prop["type"].as_str().expect("a type"),
                if prop["required"] == json!(true) {
                    "yes"
                } else {
                    "no"
                },
                prop["default"].as_str().unwrap_or(""),
                values.join(", "),
                prop["class"].as_str().expect("a class"),
                prop["since"],
            ));
        }
    }
    out.push_str("\n## Records\n\n");
    out.push_str(
        "Each record ends in `props`. The host reads the properties listed here \
         and ignores the others.\n\n| Record | Properties |\n|---|---|\n",
    );
    for record in file["records"].as_array().expect("records") {
        let props: Vec<String> = record["props"]
            .as_array()
            .expect("props")
            .iter()
            .map(|prop| format!("`{}`", prop["name"].as_str().expect("a name")))
            .collect();
        out.push_str(&format!(
            "| `{}` | {} |\n",
            record["record"].as_str().expect("a record"),
            if props.is_empty() {
                "none".to_owned()
            } else {
                props.join(", ")
            }
        ));
    }
    out.push_str("\n## Extensions\n\n");
    let extensions = file["extensions"].as_array().expect("extensions");
    if extensions.is_empty() {
        out.push_str("This level knows no extension.\n");
    } else {
        for extension in extensions {
            out.push_str(&format!(
                "- `{}` since {}\n",
                extension["kind"].as_str().expect("a kind"),
                extension["since"]
            ));
        }
    }
    out.push_str("\n## Rules\n\n| Rule | Outcome |\n|---|---|\n");
    for rule in file["rules"].as_array().expect("rules") {
        out.push_str(&format!(
            "| `{}` | {} |\n",
            rule["id"].as_str().expect("an id"),
            rule["outcome"].as_str().expect("an outcome")
        ));
    }
    out
}

#[test]
fn the_public_levels_table_matches_the_vocabulary() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vocabulary-levels.md");
    let rendered = levels_table(&file());
    if std::env::var_os("UPDATE_LEVELS_TABLE").is_some() {
        std::fs::write(&path, &rendered).expect("writes the table");
    }
    let on_disk = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert!(
        on_disk == rendered,
        "vocabulary-levels.md is out of date: run the test with UPDATE_LEVELS_TABLE=1"
    );
}
