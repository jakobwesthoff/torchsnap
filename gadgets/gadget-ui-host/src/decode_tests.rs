// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the decoder: what the typed tree refuses, with its path and
//! reason; the bounds on untrusted text (size, objects, list elements,
//! depth); what the console is shown; and what an older gadget may still
//! send. Each case fails alone.

use torchsnap_ui_kit::Primitive;

use crate::decode::{decode, detail_of};
use crate::model::{Caps, Refusal, RefusalKind, validate_catalog, validate_results};
use crate::test_support::json;

/// The refusal of `text` read as a tree of primitives.
fn refused(text: &str) -> Refusal {
    decode::<Primitive<String>>(&json(text), "view", &Caps::HOST).expect_err("the text is refused")
}

/// A text node with the given body of its props object.
fn text(body: &str) -> String {
    format!(r#"{{"text":{{{body}}}}}"#)
}

// --- what the types refuse ------------------------------------------------

#[test]
fn a_wrong_type_refuses_with_its_path_and_reason() {
    let refusal = refused(&text(r#""text": 5"#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal
            .detail
            .starts_with("view.text.text: invalid type: integer `5`"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_number_past_its_declared_width_refuses() {
    for (given, case) in [("-1", "negative"), ("4294967296", "past u32")] {
        let refusal = refused(&text(&format!(
            r#""text": "x", "highlights": [0, {given}]"#
        )));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{case}");
        assert!(
            refusal.detail.contains("text.highlights[1]"),
            "{case}: {}",
            refusal.detail
        );
    }
}

#[test]
fn a_missing_required_field_refuses() {
    let refusal = refused(r#"{"actionable":{"key":"a","label":"A"}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("missing field `child`"),
        "{}",
        refusal.detail
    );
    assert!(
        refusal.detail.starts_with("view.actionable"),
        "{}",
        refusal.detail
    );
}

#[test]
fn an_unknown_token_refuses_and_names_the_set() {
    let refusal = refused(&text(r#""text": "x", "size": "neon""#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("unknown variant `neon`"),
        "{}",
        refusal.detail
    );
    assert!(refusal.detail.contains("`2xs`"), "{}", refusal.detail);
}

#[test]
fn an_unknown_time_style_refuses() {
    let refusal = refused(r#"{"time":{"unix_seconds":5,"style":"sundial"}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.contains("time.style"), "{}", refusal.detail);
}

#[test]
fn an_unknown_kind_refuses() {
    let refusal = refused(r#"{"sparkline":{}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("unknown variant `sparkline`"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_field_a_primitive_does_not_know_refuses() {
    let refusal = refused(&text(r#""text": "x", "shout": true"#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("unknown field `shout`"),
        "{}",
        refusal.detail
    );
}

/// GPUI draws one border colour per element, so the colour per side that
/// an earlier tree shape allowed is refused instead of reduced to one.
#[test]
fn a_border_with_a_colour_per_side_refuses_with_its_path() {
    let tree = r#"{"div":{"key":"k","look":{"base":{"border":{"left":"divider"}}}}}"#;
    let refusal = refused(tree);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.starts_with("view.div.look.base.border:"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_field_given_twice_refuses() {
    let refusal = refused(&text(r#""text": "a", "text": "b""#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("duplicate field `text`"),
        "{}",
        refusal.detail
    );
}

#[test]
fn text_that_is_not_json_refuses() {
    let refusal = refused("{not json");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.starts_with("view: "), "{}", refusal.detail);
}

#[test]
fn text_after_the_tree_refuses() {
    let refusal = refused(&format!("{} []", text(r#""text": "x""#)));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.contains("trailing"), "{}", refusal.detail);
}

#[test]
fn null_for_a_field_that_may_not_be_empty_refuses() {
    let refusal = refused(r#"{"actionable":{"key":null,"label":"A","child":{"text":{}}}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("actionable.key"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_node_object_with_two_kinds_refuses() {
    let refusal = refused(r#"{"text":{},"markdown":{"source":"x"}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
}

// --- what an older or newer gadget may still send ------------------------------

#[test]
fn a_response_without_its_items_refuses_instead_of_reading_as_empty() {
    for (root, tree) in [
        ("results", json(r#"{"text":{"text":"x"}}"#)),
        ("catalog", json("{}")),
    ] {
        let refusal = if root == "results" {
            validate_results(&tree, &Caps::HOST).expect_err("no items")
        } else {
            validate_catalog(&tree, &Caps::HOST).expect_err("no items")
        };
        assert_eq!(refusal.kind, RefusalKind::Decode, "{root}");
        assert!(
            refusal
                .detail
                .starts_with(&format!("{root}: missing field `items`")),
            "{}",
            refusal.detail
        );
    }
}

/// A result row with `item` as the body of its `item` object.
fn one_row(item: &str) -> torchsnap_gadget_ui::model::TreeJson {
    json(format!(
        r#"{{"items":[{{"item":{{"key":"a","title":"Alpha",{item}}},"score":1}}]}}"#
    ))
}

/// A row may carry a field this host does not know, but a row's actions
/// are strict as an actionable's: a misspelt slot or flag would drop the
/// action or its confirmation (F1).
#[test]
fn a_row_ignores_an_unknown_field_but_its_actions_refuse_one() {
    validate_results(&one_row(r#""tint":"red""#), &Caps::HOST)
        .expect("an unknown row field is ignored");
    for (actions, field) in [
        (
            r#""actions":{"delete":{"command":"x","destructve":true}}"#,
            "destructve",
        ),
        (
            r#""actions":{"open-settings":{"command":"x"}}"#,
            "open-settings",
        ),
    ] {
        let refusal = validate_results(&one_row(actions), &Caps::HOST)
            .expect_err("an unknown field of a row's actions");
        assert_eq!(refusal.kind, RefusalKind::Decode);
        assert!(
            refusal.detail.contains(&format!("unknown field `{field}`")),
            "{}",
            refusal.detail
        );
    }
}

/// The rows' JSON is snake_case as the primitives' is (F20).
#[test]
fn a_row_s_fields_slots_and_icon_kinds_are_snake_case() {
    let row = one_row(
        r#""title_highlights":[0,1],"subtitle":"Beta","subtitle_highlights":[0],"icon":{"hero_icon":"bolt"},"actions":{"open_settings":{"command":"s"}}"#,
    );
    let checked = validate_results(&row, &Caps::HOST).expect("a snake_case row reads");
    let item = &checked.items()[0];
    assert_eq!(item.title_highlights(), [0, 1]);
    assert_eq!(item.subtitle_highlights(), [0]);
    assert!(item.icon().is_some());
    assert!(item.actions().open_settings.is_some());
    let kebab = validate_results(&one_row(r#""icon":{"hero-icon":"bolt"}"#), &Caps::HOST)
        .expect_err("a kebab-case icon kind is unknown");
    assert_eq!(kebab.kind, RefusalKind::Decode);
}

#[test]
fn text_over_the_byte_cap_is_refused_before_it_is_read() {
    let big = text(&format!(
        r#""text":"{}""#,
        "x".repeat(Caps::HOST.json_bytes)
    ));
    let refusal = refused(&big);
    assert_eq!(refusal.kind, RefusalKind::TooLarge);
    assert!(refusal.detail.starts_with("view: "), "{}", refusal.detail);
}

#[test]
fn more_objects_than_the_node_limit_allows_are_refused_before_anything_is_built() {
    // One object of empty member objects, one more than the bound, holds
    // no array element, so the object count alone refuses it.
    let bound = crate::decode::MAX_OBJECTS_PER_NODE * Caps::HOST.nodes
        + crate::decode::MAX_OBJECTS_PER_LIST_ELEMENT * Caps::HOST.tree_list_elements;
    let wire = objects(bound + 1);
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert!(refusal.detail.contains("objects"), "{}", refusal.detail);
}

#[test]
fn more_list_elements_than_the_list_limits_allow_are_refused_before_anything_is_built() {
    let offsets = vec!["0"; 60_000].join(",");
    let wire = text(&format!(r#""text": "x", "highlights": [{offsets}]"#));
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::TooManyListElements);
    assert!(
        refusal.detail.contains("list elements"),
        "{}",
        refusal.detail
    );
}

/// `depth` nested arrays, which only the depth limit of the parser stops.
fn arrays(depth: usize) -> String {
    format!("{}{}", "[".repeat(depth), "]".repeat(depth))
}

#[test]
fn the_parser_reads_127_levels_and_refuses_the_128th() {
    let at = |depth| decode::<serde_json::Value>(&json(arrays(depth)), "view", &Caps::HOST);
    assert!(at(127).is_ok());
    let refusal = at(128).expect_err("past the parser's limit");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("recursion limit"),
        "{}",
        refusal.detail
    );
}

/// A chain of `divs` divs around `inner`; each div takes three JSON levels
/// (its node, its props and its children).
fn div_chain(divs: usize, inner: &str) -> String {
    let mut node = inner.to_owned();
    for _ in 0..divs {
        node = format!(r#"{{"div":{{"children":[{node}]}}}}"#);
    }
    node
}

#[test]
fn a_chain_of_41_divs_decodes_and_one_of_42_does_not() {
    let decoded = |divs| {
        decode::<Primitive<String>>(
            &json(div_chain(divs, r#"{"text":{}}"#)),
            "view",
            &Caps::HOST,
        )
    };
    assert!(decoded(41).is_ok());
    let refusal = decoded(42).expect_err("past the parser's limit");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("recursion limit"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_huge_variant_name_is_cut_in_the_detail() {
    let wire = text(&format!(
        r#""text": "x", "size": "{}""#,
        "n".repeat(1 << 20)
    ));
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.len() < 600, "{} bytes", refusal.detail.len());
}

#[test]
fn control_characters_of_the_input_do_not_reach_the_detail() {
    let wire = text(r#""text": "x", "size": "a\u0007b\u001bc""#);
    let refusal = refused(&wire);
    assert!(
        !refusal.detail.chars().any(char::is_control),
        "{:?}",
        refusal.detail
    );
}

#[test]
fn the_detail_is_built_from_at_most_a_kilobyte_of_each_part() {
    let path = "p".repeat(16 << 20);
    let reason = "r".repeat(16 << 20);
    let detail = detail_of("view", &path, &reason);
    assert!(detail.len() < 600, "{} bytes", detail.len());
}

#[test]
fn a_deep_path_keeps_its_end_and_the_reason_keeps_its_budget() {
    let wire = div_chain(40, r#"{"text":{"text":"x","size":"neon"}}"#);
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    let (path, reason) = refusal
        .detail
        .split_once(": ")
        .expect("a path and a reason");
    assert!(path.ends_with(".size"), "{path}");
    assert!(path.contains('…'), "{path}");
    assert!(reason.contains("unknown variant `neon`"), "{reason}");
}

// --- the node limit names its node ----------------------------------------------------

/// A div of `count` texts, 80 000 objects at 40 000, with an unknown field
/// `x` in front of its children that holds `unknown`. The scan reads the
/// whole text before the typed decode, so what it cannot read refuses the
/// tree before a primitive could refuse the field.
fn dividers_after(unknown: &str, count: usize) -> String {
    let text = r#"{"text":{}}"#;
    format!(
        r#"{{"div":{{"x":{unknown},"children":[{}]}}}}"#,
        vec![text; count].join(",")
    )
}

#[test]
fn a_number_in_an_unknown_field_that_the_scan_cannot_read_refuses_the_tree() {
    let refusal = refused(&dividers_after("1e400", 40_000));
    assert_eq!(refusal.kind, RefusalKind::Decode, "{}", refusal.detail);
}

#[test]
fn a_lone_surrogate_in_an_unknown_field_refuses_the_tree() {
    let refusal = refused(&dividers_after(r#""\ud800""#, 40_000));
    assert_eq!(refusal.kind, RefusalKind::Decode, "{}", refusal.detail);
}

#[test]
fn an_unknown_field_nested_past_the_parsers_limit_refuses_the_tree() {
    let deep = format!("{}{}", "[".repeat(129), "]".repeat(129));
    let refusal = refused(&dividers_after(&deep, 40_000));
    assert_eq!(refusal.kind, RefusalKind::Decode, "{}", refusal.detail);
}

// --- the bounds of the scan stay above what the data caps allow ---------------------

#[test]
fn the_objects_of_each_shape_stay_within_the_bound_per_unit() {
    use crate::decode::{MAX_OBJECTS_PER_LIST_ELEMENT, MAX_OBJECTS_PER_NODE, measure};
    // A result row with every slot and an icon is the largest unit.
    let slot = r#"{"label":"a","command":"c","destructive":true}"#;
    let row = format!(
        r#"{{"item":{{"key":"a","title":"t","icon":{{"emoji":"x"}},"actions":{{"primary":{slot},"secondary":{slot},"copy":{slot},"reveal":{slot},"delete":{slot},"open_settings":{slot}}}}},"score":1}}"#
    );
    assert!(measure(&row).0 <= MAX_OBJECTS_PER_NODE, "a row");
    let section = r#"{"title":"t","first":0}"#;
    assert!(
        measure(section).0 <= MAX_OBJECTS_PER_LIST_ELEMENT,
        "a section"
    );
}

fn scanned(text: &str, caps: &Caps) -> Result<serde_json::Value, crate::model::Refusal> {
    decode::<serde_json::Value>(&json(text), "view", caps)
}

/// A tree of two nodes and two list elements bounds the scan at two
/// nodes' and two list elements' objects and 12 list elements.
const SMALL: Caps = Caps {
    nodes: 2,
    tree_list_elements: 2,
    ..Caps::HOST
};

/// An object of `count` objects: itself and `count - 1` empty ones.
fn objects(count: usize) -> String {
    let members: Vec<String> = (1..count)
        .map(|index| format!(r#""k{index}":{{}}"#))
        .collect();
    format!("{{{}}}", members.join(","))
}

#[test]
fn the_scan_allows_its_objects_a_node_and_a_list_element() {
    let bound =
        2 * crate::decode::MAX_OBJECTS_PER_NODE + 2 * crate::decode::MAX_OBJECTS_PER_LIST_ELEMENT;
    assert!(scanned(&objects(bound), &SMALL).is_ok());
    let refusal = scanned(&objects(bound + 1), &SMALL).expect_err("one object too many");
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert!(
        refusal
            .detail
            .contains(&format!("more than {bound} objects")),
        "{}",
        refusal.detail
    );
}

#[test]
fn the_scan_allows_three_list_elements_a_node_and_three_a_list_element() {
    let list = |count: usize| format!("[{}]", vec!["0"; count].join(","));
    assert!(scanned(&list(12), &SMALL).is_ok());
    let refusal = scanned(&list(13), &SMALL).expect_err("one element too many");
    assert_eq!(refusal.kind, RefusalKind::TooManyListElements);
    assert!(
        refusal.detail.contains("more than 12 list elements"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_text_of_exactly_the_byte_cap_is_read() {
    let caps = Caps {
        json_bytes: 10,
        ..Caps::HOST
    };
    assert!(scanned("[1,2,3,45]", &caps).is_ok());
    let refusal = scanned("[1,2,3,456]", &caps).expect_err("one byte over");
    assert_eq!(refusal.kind, RefusalKind::TooLarge);
}

#[test]
fn a_detail_cut_in_the_middle_of_a_character_ends_before_it() {
    // The path is 1 022 bytes of two-byte characters, an `a` and one more
    // character across the 1 024-byte read limit; the console keeps the
    // last 256 bytes of what was read, starting in the middle of a
    // character.
    let path = format!("{}a{}", "é".repeat(511), "é".repeat(10));
    let detail = detail_of("view", &path, "r");
    let tail = format!("view.…{}a: r", "é".repeat(127));
    assert_eq!(detail, tail);
}
