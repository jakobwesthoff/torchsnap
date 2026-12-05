// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the decoder: what the typed tree refuses, with its path and
//! reason; the bounds on untrusted text (size, objects, list elements,
//! depth); what the console is shown; and what an older gadget may still
//! send. Each case fails alone.

use torchsnap_gadget_ui::model::{Kind, Node};

use crate::decode::{decode, detail_of};
use crate::model::{
    Caps, RefusalKind, validate_catalog, validate_content, validate_inline, validate_results,
    validate_stats, validate_view,
};
use crate::test_support::{json, refusal_of_view};

fn refused(text: &str) -> crate::model::Refusal {
    refusal_of_view(&json(text))
}

/// A badge node with the given body of its variant object.
fn badge(body: &str) -> String {
    format!(r#"{{"kind":{{"ts.badge":{{{body}}}}}}}"#)
}

/// A text node with the given body of its variant object.
fn text(body: &str) -> String {
    format!(r#"{{"kind":{{"ts.text":{{{body}}}}}}}"#)
}

// --- what the types refuse ------------------------------------------------

#[test]
fn a_wrong_type_refuses_with_its_path_and_reason() {
    let refusal = refused(&badge(r#""label": 5"#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal
            .detail
            .starts_with("view.kind.ts.badge.label: invalid type: integer `5`"),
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
            refusal.detail.contains("kind.ts.text.highlights[1]"),
            "{case}: {}",
            refusal.detail
        );
    }
}

#[test]
fn a_missing_required_field_refuses() {
    let refusal = refused(&badge(r#""tone": "accent""#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("missing field `label`"),
        "{}",
        refusal.detail
    );
    assert!(
        refusal.detail.starts_with("view.kind.ts.badge"),
        "{}",
        refusal.detail
    );
}

#[test]
fn an_unknown_tone_refuses_and_names_the_set() {
    let refusal = refused(&badge(r#""label": "x", "tone": "neon""#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("unknown variant `neon`"),
        "{}",
        refusal.detail
    );
    assert!(refusal.detail.contains("`danger`"), "{}", refusal.detail);
}

#[test]
fn an_unknown_gap_refuses() {
    let wire = r#"{"kind":{"ts.stack":{"gap":"huge"}}}"#;
    assert_eq!(refused(wire).kind, RefusalKind::Decode);
    assert!(refused(wire).detail.contains("kind.ts.stack.gap"));
}

#[test]
fn an_unknown_text_style_refuses() {
    let refusal = refused(&text(r#""text": "x", "style": "comic""#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("kind.ts.text.style"),
        "{}",
        refusal.detail
    );
}

#[test]
fn an_unknown_time_style_refuses() {
    let wire = r#"{"kind":{"ts.time":{"unix-seconds":5,"style":"sundial"}}}"#;
    let refusal = refused(wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("kind.ts.time.style"),
        "{}",
        refusal.detail
    );
}

#[test]
fn an_unknown_kind_refuses() {
    let refusal = refused(r#"{"kind":{"ts.sparkline":{}}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("unknown variant `ts.sparkline`"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_field_given_twice_refuses() {
    let refusal = refused(&badge(r#""label": "a", "label": "b""#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("duplicate field `label`"),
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
    let refusal = refused(&format!("{} []", badge(r#""label": "x""#)));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.contains("trailing"), "{}", refusal.detail);
}

#[test]
fn null_for_a_field_that_may_not_be_empty_refuses() {
    let refusal = refused(&badge(r#""label": null"#));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("kind.ts.badge.label"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_kind_object_with_two_kinds_refuses_with_a_reason_that_names_it() {
    let wire = r#"{"kind":{"ts.divider":{},"ts.spacer":{}}}"#;
    let refusal = refused(wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal
            .detail
            .ends_with("the kind object must end after its one kind"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_stray_token_after_the_kind_refuses_with_the_same_reason() {
    let wire = r#"{"kind":{"ts.divider":{} x}}"#;
    let refusal = refused(wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal
            .detail
            .ends_with("the kind object must end after its one kind"),
        "{}",
        refusal.detail
    );
}

// --- what an older or newer gadget may still send ------------------------------

#[test]
fn a_field_the_types_do_not_know_is_ignored() {
    let wire = badge(r#""label": "x", "sparkle": {"deep": [1, 2, 3]}"#);
    assert!(validate_view(&json(wire), &Caps::HOST).is_ok());
}

#[test]
fn a_field_the_types_do_not_know_may_be_given_twice() {
    let wire = badge(r#""label": "x", "sparkle": 1, "sparkle": 2"#);
    assert!(validate_view(&json(wire), &Caps::HOST).is_ok());
}

#[test]
fn a_field_with_a_default_may_be_left_out() {
    let wire = r#"{"kind":{"ts.stack":{}}}"#;
    assert!(validate_view(&json(wire), &Caps::HOST).is_ok());
}

#[test]
fn an_action_key_on_a_leaf_is_ignored() {
    let wire = badge(r#""label": "x", "action.primary.command": "run""#);
    assert!(validate_view(&json(wire), &Caps::HOST).is_ok());
}

// --- actions in content ---------------------------------------------------

/// An inline whose content is a collection of one item with an action: the
/// content type holds no command, so no action can be read.
const INLINE_WITH_AN_ACTION_IN_ITS_CONTENT: &str = r#"{"score":5,"inline":{"key":"k","title":"t",
    "content":{"kind":{"ts.collection":{"label":"l","total":1,
        "layout":{"rows":{}},
        "items":[{"key":"a","title":"A","actions":{"primary":{"label":"Go","command":"run"}}}]}}}}}"#;

#[test]
fn an_action_in_an_inline_contents_collection_refuses_at_its_path() {
    let refusal = match validate_inline(&json(INLINE_WITH_AN_ACTION_IN_ITS_CONTENT), &Caps::HOST) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal,
    };
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.starts_with("inline."), "{}", refusal.detail);
    assert!(
        refusal.detail.contains("actions.primary.command"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_response_without_its_items_refuses_instead_of_reading_as_empty() {
    for (root, tree) in [
        ("results", json(r#"{"kind":{"ts.badge":{"label":"x"}}}"#)),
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

#[test]
fn content_that_is_not_a_node_refuses_as_content() {
    let refusal = validate_content(&json("[]"), &Caps::HOST).expect_err("a list is no node");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.starts_with("content: "),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_stats_tree_that_is_not_a_node_refuses_as_stats() {
    let refusal = validate_stats(&json("5"), &Caps::HOST).expect_err("a number is no node");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.starts_with("stats: "), "{}", refusal.detail);
}

// --- the bounds on untrusted text ------------------------------------------------

#[test]
fn text_over_the_byte_cap_is_refused_before_it_is_read() {
    let big = format!(
        r#"{{"kind":{{"ts.code":{{"text":"{}"}}}}}}"#,
        "x".repeat(Caps::HOST.json_bytes)
    );
    let refusal = refused(&big);
    assert_eq!(refusal.kind, RefusalKind::TooLarge);
    assert!(refusal.detail.starts_with("view: "), "{}", refusal.detail);
}

#[test]
fn text_just_under_the_byte_cap_is_read() {
    // The text cap of the tree refuses it later, which proves the decoder
    // let it through.
    let size = Caps::HOST.json_bytes - 64;
    let big = format!(
        r#"{{"kind":{{"ts.code":{{"text":"{}"}}}}}}"#,
        "x".repeat(size)
    );
    assert_eq!(refused(&big).kind, RefusalKind::TooMuchText);
}

#[test]
fn more_objects_than_the_node_limit_allows_are_refused_before_anything_is_built() {
    let dividers = vec![r#"{"kind":{"ts.divider":{}}}"#; 30_000].join(",");
    let wire = format!(r#"{{"kind":{{"ts.stack":{{"children":[{dividers}]}}}}}}"#);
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

/// A scroll chain of `scrolls` nodes around a divider; each scroll takes
/// three JSON levels.
fn scroll_chain(scrolls: usize) -> String {
    let mut node = r#"{"kind":{"ts.divider":{}}}"#.to_owned();
    for _ in 0..scrolls {
        node = format!(r#"{{"key":"s","kind":{{"ts.scroll":{{"child":{node}}}}}}}"#);
    }
    node
}

#[test]
fn a_chain_of_41_scrolls_decodes_and_one_of_42_does_not() {
    let decoded =
        |scrolls| decode::<Node<String>>(&json(scroll_chain(scrolls)), "view", &Caps::HOST);
    assert!(decoded(41).is_ok());
    let refusal = decoded(42).expect_err("past the parser's limit");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("recursion limit"),
        "{}",
        refusal.detail
    );
}

/// The deepest accepted tree and a hostile one, read on the stack that
/// is left under a gadget's own wasm frames: the 2 MiB of a worker thread
/// less the 512 KiB wasmtime allows a guest.
#[test]
fn deep_text_is_read_or_refused_on_the_stack_a_guest_leaves() {
    let handle = std::thread::Builder::new()
        .stack_size(1536 * 1024)
        .spawn(|| {
            let deepest = decode::<Node<String>>(&json(scroll_chain(41)), "view", &Caps::HOST)
                .expect("41 scrolls decode");
            assert!(matches!(deepest.kind(), Kind::Scroll(_)));
            drop(deepest);
            // The count pass, the search for the node past the limit and the
            // walk run on the same stack.
            let deep = validate_view(&json(scroll_chain(41)), &Caps::HOST);
            assert_eq!(
                deep.expect_err("past the depth limit").kind,
                RefusalKind::TooDeep
            );
            let wide = validate_view(&json(scroll_chain(20)), &Caps::HOST);
            assert!(wide.is_ok(), "20 scrolls");
            for depth in [2_000, 20_000] {
                let refusal =
                    decode::<serde_json::Value>(&json(arrays(depth)), "view", &Caps::HOST)
                        .expect_err("past the parser's limit");
                assert_eq!(refusal.kind, RefusalKind::Decode, "{depth}");
            }
        })
        .expect("the thread starts");
    handle.join().expect("no overflow, no panic");
}

// --- what the console is shown ------------------------------------------------

#[test]
fn a_huge_variant_name_is_cut_in_the_detail() {
    let wire = badge(&format!(
        r#""label": "x", "tone": "{}""#,
        "n".repeat(1 << 20)
    ));
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(refusal.detail.len() < 600, "{} bytes", refusal.detail.len());
}

#[test]
fn control_characters_of_the_input_do_not_reach_the_detail() {
    let wire = badge(r#""label": "x", "tone": "a\u0007b\u001bc""#);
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
    let wire = scroll_chain(40).replace(
        r#"{"kind":{"ts.divider":{}}}"#,
        r#"{"kind":{"ts.badge":{"label":"x","tone":"neon"}}}"#,
    );
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    let (path, reason) = refusal
        .detail
        .split_once(": ")
        .expect("a path and a reason");
    assert!(path.ends_with(".tone"), "{path}");
    assert!(path.contains('…'), "{path}");
    assert!(reason.contains("unknown variant `neon`"), "{reason}");
}

// --- the node limit names its node ----------------------------------------------------

/// A root stack of nine stacks, each holding 250 dividers: 2 260 nodes,
/// every container within the 256 children the walk keeps. The 2001st
/// node is the 242nd divider of the eighth stack.
fn nine_stacks_of_dividers(outer_key: &str) -> String {
    let divider = r#"{"kind":{"ts.divider":{}}}"#;
    let dividers = vec![divider; 250].join(",");
    let stacks = (0..9)
        .map(|index| {
            format!(r#"{{"key":"k{index}","kind":{{"ts.stack":{{"children":[{dividers}]}}}}}}"#)
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"key":"{outer_key}","kind":{{"ts.stack":{{"children":[{stacks}]}}}}}}"#)
}

#[test]
fn a_tree_past_the_node_limit_names_the_node_that_crosses_it() {
    let refusal = refused(&nine_stacks_of_dividers("outer"));
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert!(
        refusal
            .detail
            .starts_with("/outer/k7/#241: node number 2001 of the tree brings it past its limit"),
        "{}",
        refusal.detail
    );
}

#[test]
fn the_node_that_crosses_the_limit_past_a_containers_cut_is_not_named() {
    // The walk keeps 256 children of a container, so the 257th has no
    // path of its own to name. The tree has 1 + 1 742 + 1 + 257 nodes,
    // and the 2001st is that 257th child.
    let divider = r#"{"kind":{"ts.divider":{}}}"#;
    let stack_of = |count: usize| {
        let children = vec![divider; count].join(",");
        format!(r#"{{"kind":{{"ts.stack":{{"children":[{children}]}}}}}}"#)
    };
    let mut first = vec![stack_of(250); 6];
    first.push(stack_of(234));
    let first = format!(
        r#"{{"kind":{{"ts.stack":{{"children":[{}]}}}}}}"#,
        first.join(",")
    );
    let wire = format!(
        r#"{{"kind":{{"ts.stack":{{"children":[{first},{}]}}}}}}"#,
        stack_of(257)
    );
    let refusal = refused(&wire);
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert_eq!(
        refusal.detail,
        format!("2001 nodes, the limit is {}", Caps::HOST.nodes)
    );
}

#[test]
fn a_null_fraction_is_an_indeterminate_bar() {
    use crate::model::ValidKind;
    let tree = json(r#"{"kind":{"ts.progress":{"label":"Syncing","fraction":null}}}"#);
    let checked = validate_view(&tree, &Caps::HOST).expect("a null fraction is a bar");
    let bar = checked.value.header().first().expect("the bar is the root");
    assert!(matches!(
        bar.kind(),
        ValidKind::Progress { fraction: None, .. }
    ));
    assert!(checked.diagnostics.is_empty());
}

// --- a text the scan cannot read is never decoded unbounded --------------------

/// A stack of `count` dividers, 120 000 objects at 40 000, with an unknown
/// field `x` in front of it that holds `unknown`. The typed decode skips an
/// unknown field without parsing it, so the scan has to refuse what only the
/// scan reads.
fn dividers_after(unknown: &str, count: usize) -> String {
    let divider = r#"{"kind":{"ts.divider":{}}}"#;
    format!(
        r#"{{"x":{unknown},"kind":{{"ts.stack":{{"children":[{}]}}}}}}"#,
        vec![divider; count].join(",")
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

/// A facts node of `count` lines that each hold a time: three objects a
/// line.
fn time_facts(count: usize) -> String {
    let line = r#"{"label":"","value":{"time":{"unix-seconds":0,"style":"date-time"}}}"#;
    format!(
        r#"{{"kind":{{"ts.facts":{{"facts":[{}]}}}}}}"#,
        vec![line; count].join(",")
    )
}

#[test]
fn the_most_time_facts_the_data_caps_allow_are_not_refused_by_the_scan() {
    // Three nodes within the list limit of 4 096 each and the tree's 16 384
    // list elements together: 11 462 lines, 34 386 objects, over what a
    // node count of 4 alone would allow.
    let stack = format!(
        r#"{{"kind":{{"ts.stack":{{"children":[{},{},{}]}}}}}}"#,
        time_facts(4096),
        time_facts(4096),
        time_facts(3270)
    );
    let checked = validate_view(&json(stack), &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("the data caps allow this tree: {refusal}"));
    // The validator keeps what a facts node may show and says so.
    assert!(!checked.diagnostics.is_empty());
}

#[test]
fn the_objects_of_each_shape_stay_within_the_bound_per_unit() {
    use crate::decode::{OBJECTS_PER_LIST_ELEMENT, OBJECTS_PER_NODE, measure};
    // A result row with every slot and an icon is the largest unit.
    let slot = r#"{"label":"a","command":"c","destructive":true}"#;
    let row = format!(
        r#"{{"item":{{"key":"a","title":"t","icon":{{"emoji":"x"}},"actions":{{"primary":{slot},"secondary":{slot},"copy":{slot},"reveal":{slot},"delete":{slot},"open-settings":{slot}}}}},"score":1}}"#
    );
    assert!(measure(&row).0 <= OBJECTS_PER_NODE, "a row");
    let fact = r#"{"label":"","value":{"time":{"unix-seconds":0,"style":"date-time"}}}"#;
    assert!(measure(fact).0 <= OBJECTS_PER_LIST_ELEMENT, "a fact");
    let section = r#"{"title":"t","first":0}"#;
    assert!(measure(section).0 <= OBJECTS_PER_LIST_ELEMENT, "a section");
    let accessory = r#"{"time":{"unix-seconds":0,"style":"date-time"}}"#;
    assert!(
        measure(accessory).0 <= OBJECTS_PER_LIST_ELEMENT,
        "an accessory"
    );
}

#[test]
fn a_label_on_the_empty_states_action_counts_toward_the_text_cap() {
    let label = "a".repeat(3 * 1024 * 1024);
    let tree = format!(
        r#"{{"kind":{{"ts.collection":{{"label":"L","layout":{{"rows":{{}}}},"empty-action":{{"label":"{label}","command":"x"}}}}}}}}"#
    );
    let refusal = refused(&tree);
    assert_eq!(refusal.kind, RefusalKind::TooMuchText, "{}", refusal.detail);
}

// --- a collection without a total is the whole list --------------------------

#[test]
fn a_collection_without_a_total_is_a_whole_list() {
    let tree = json(
        r#"{"kind":{"ts.collection":{"label":"L","layout":{"rows":{}},"items":[{"key":"a","title":"A"},{"key":"b","title":"B"}]}}}"#,
    );
    let checked =
        validate_view(&tree, &Caps::HOST).expect("an older gadget may leave out the total");
    let collection = checked.value.collection().expect("a collection");
    assert_eq!(collection.total(), 2);
    assert_eq!(collection.offset(), 0);
}

#[test]
fn an_offset_without_a_total_is_refused() {
    let tree = json(
        r#"{"kind":{"ts.collection":{"label":"L","layout":{"rows":{}},"offset":1,"items":[{"key":"a","title":"A"}]}}}"#,
    );
    let refusal = refusal_of_view(&tree);
    assert_eq!(refusal.kind, RefusalKind::Window, "{}", refusal.detail);
}

#[test]
fn a_syntax_error_inside_a_kind_object_keeps_its_own_reason() {
    let refusal = refused(r#"{"kind":{"ts.badge" 5}}"#);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        !refusal.detail.contains("must end after its one kind"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_key_with_bidi_controls_does_not_reach_the_node_limit_detail() {
    // The 2001st node is the 2000th row, whose key holds a right-to-left
    // override.
    let rows: Vec<String> = (0..2_000)
        .map(|index| {
            let key = if index == 1_999 {
                "a\\u202eb".to_owned()
            } else {
                format!("k{index}")
            };
            format!(r#"{{"key":"{key}","title":"t"}}"#)
        })
        .collect();
    let tree = format!(
        r#"{{"kind":{{"ts.collection":{{"label":"L","total":2000,"layout":{{"rows":{{}}}},"items":[{}]}}}}}}"#,
        rows.join(",")
    );
    let refusal = refused(&tree);
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert!(
        refusal.detail.contains("node number 2001"),
        "{}",
        refusal.detail
    );
    assert!(!refusal.detail.contains('\u{202e}'), "{:?}", refusal.detail);
}

#[test]
fn an_accessory_badge_and_a_time_fact_may_leave_out_their_tone_and_style() {
    let tree = json(
        r#"{"kind":{"ts.collection":{"label":"L","total":1,"layout":{"rows":{}},"items":[{"key":"a","title":"A","accessories":[{"badge":{"label":"new"}}]}]}}}"#,
    );
    validate_view(&tree, &Caps::HOST).expect("a badge without a tone");
    let facts = json(
        r#"{"kind":{"ts.facts":{"facts":[{"label":"t","value":{"time":{"unix-seconds":0}}}]}}}"#,
    );
    validate_view(&facts, &Caps::HOST).expect("a time without a style");
}

// --- where each bound draws its line ---------------------------------------------------

fn scanned(text: &str, caps: &Caps) -> Result<serde_json::Value, crate::model::Refusal> {
    decode::<serde_json::Value>(&json(text), "view", caps)
}

/// A tree of two nodes and two list elements bounds the scan at 26
/// objects (10 a node, 3 a list element) and 12 list elements.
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
fn the_scan_allows_ten_objects_a_node_and_three_a_list_element() {
    assert!(scanned(&objects(26), &SMALL).is_ok());
    let refusal = scanned(&objects(27), &SMALL).expect_err("one object too many");
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert!(
        refusal.detail.contains("more than 26 objects"),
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
