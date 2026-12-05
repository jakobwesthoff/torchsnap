// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the wire rules, the caps, the cleaning and the repairs of
//! [`model::validate_content`]. Every rule has a case that fails alone.

use crate::model;
use crate::model::{Caps, Checked, DiagnosticKind, RefusalKind, ValidKind, ValidNode};
use torchsnap_gadget_ui::ui::{self, FactValue, Gap, TextStyle, Tone};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Icon, Never, Prop, Value};

fn node(kind: &str, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.into(),
        key: None,
        props,
        children,
    }
}

fn keyed(key: &str, mut node: WireNode) -> WireNode {
    node.key = Some(key.into());
    node
}

fn tree(nodes: Vec<WireNode>) -> WireTree {
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

fn p(name: &str, value: Value) -> Prop {
    Prop::new(name, value)
}

fn t(name: &str, value: &str) -> Prop {
    Prop::new(name, Value::Text(value.into()))
}

fn text_node(content: &str) -> WireNode {
    node("ts.text", vec![t("text", content)], vec![])
}

fn stack(children: Vec<u32>) -> WireNode {
    node("ts.stack", vec![], children)
}

fn run(wire: &WireTree) -> Result<Checked<ValidNode<Icon>>, model::Refusal> {
    model::validate_content(wire, &Caps::HOST)
}

fn refusal(wire: &WireTree) -> RefusalKind {
    match run(wire) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal.kind,
    }
}

fn accepted(wire: &WireTree) -> Checked<ValidNode<Icon>> {
    run(wire).unwrap_or_else(|refusal| panic!("expected a valid tree, got {refusal}"))
}

fn kinds_of(checked: &Checked<ValidNode<Icon>>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

fn children(node: &ValidNode<Icon>) -> &[ValidNode<Icon>] {
    match &node.kind {
        ValidKind::Stack { children, .. } => children,
        other => panic!("expected a stack, got {other:?}"),
    }
}

fn content_of(node: &ValidNode<Icon>) -> &str {
    match &node.kind {
        ValidKind::Text { content, .. } => content,
        other => panic!("expected a text, got {other:?}"),
    }
}

// --- wire rules --------------------------------------------------------

#[test]
fn an_empty_table_is_refused() {
    assert_eq!(refusal(&tree(vec![])), RefusalKind::EmptyTable);
}

#[test]
fn a_child_index_at_or_past_the_table_end_is_refused() {
    for index in [1, 2, u32::MAX] {
        let wire = tree(vec![stack(vec![index])]);
        assert_eq!(
            refusal(&wire),
            RefusalKind::IndexOutOfRange,
            "index {index}"
        );
    }
}

#[test]
fn a_node_referenced_twice_is_refused() {
    let wire = tree(vec![
        stack(vec![1, 2]),
        stack(vec![3]),
        stack(vec![3]),
        text_node("x"),
    ]);
    assert_eq!(refusal(&wire), RefusalKind::SharedReference);
    let twice_in_one = tree(vec![stack(vec![1, 1]), text_node("x")]);
    assert_eq!(refusal(&twice_in_one), RefusalKind::SharedReference);
}

#[test]
fn a_reference_to_a_lower_or_equal_index_is_refused() {
    let cycle = tree(vec![stack(vec![1]), stack(vec![0])]);
    assert_eq!(refusal(&cycle), RefusalKind::BackwardReference);
    let own = tree(vec![stack(vec![0])]);
    assert_eq!(refusal(&own), RefusalKind::BackwardReference);
    let back = tree(vec![stack(vec![1, 2]), stack(vec![]), stack(vec![1])]);
    assert_eq!(refusal(&back), RefusalKind::SharedReference);
}

#[test]
fn a_node_nothing_references_is_an_orphan() {
    let wire = tree(vec![stack(vec![1]), text_node("a"), text_node("orphan")]);
    assert_eq!(refusal(&wire), RefusalKind::Orphan);
}

#[test]
fn a_node_reference_in_a_property_counts_like_a_child() {
    let mut root = stack(vec![1]);
    root.props.push(p("fallback", Value::Nodes(vec![1])));
    assert_eq!(
        refusal(&tree(vec![root, text_node("a")])),
        RefusalKind::SharedReference
    );
    let mut root = stack(vec![]);
    root.props.push(p("fallback", Value::Nodes(vec![5])));
    assert_eq!(
        refusal(&tree(vec![root, text_node("a")])),
        RefusalKind::IndexOutOfRange
    );
}

#[test]
fn a_tree_level_node_reference_is_refused() {
    let mut wire = tree(vec![text_node("a")]);
    wire.props.push(p("slot", Value::Nodes(vec![0])));
    assert_eq!(refusal(&wire), RefusalKind::TreePropertyHoldsNodes);
}

#[test]
fn binary_payloads_are_refused_in_this_level() {
    let mut wire = tree(vec![text_node("a")]);
    wire.nodes[0].props.push(p("blob", Value::Data(vec![1])));
    assert_eq!(refusal(&wire), RefusalKind::DataNotSupported);
    let mut tree_level = tree(vec![text_node("a")]);
    tree_level.props.push(p("blob", Value::Data(vec![1])));
    assert_eq!(refusal(&tree_level), RefusalKind::DataNotSupported);
}

// --- caps --------------------------------------------------------------

fn flat(count: usize) -> WireTree {
    let mut nodes = vec![stack((1..count as u32).collect())];
    nodes.extend((1..count).map(|_| text_node("x")));
    tree(nodes)
}

#[test]
fn two_thousand_nodes_pass_and_one_more_is_refused() {
    assert_eq!(accepted(&flat(2000)).value.path, "/");
    assert_eq!(refusal(&flat(2001)), RefusalKind::TooManyNodes);
}

fn chain(depth: usize) -> WireTree {
    let mut nodes = Vec::new();
    for level in 0..depth {
        let children = if level + 1 < depth {
            vec![level as u32 + 1]
        } else {
            vec![]
        };
        nodes.push(stack(children));
    }
    tree(nodes)
}

#[test]
fn a_depth_of_24_passes_and_25_is_refused() {
    accepted(&chain(24));
    assert_eq!(refusal(&chain(25)), RefusalKind::TooDeep);
}

#[test]
fn children_over_256_are_cut_with_a_more_row() {
    let checked = accepted(&flat(258));
    let kids = children(&checked.value);
    assert_eq!(kids.len(), 257);
    assert_eq!(content_of(&kids[256]), "... 1 more");
    assert_eq!(kids[255].path, "/#255");
    assert_eq!(kinds_of(&checked), [DiagnosticKind::ChildrenCut]);

    let exact = accepted(&flat(257));
    assert_eq!(children(&exact.value).len(), 256);
    assert!(exact.diagnostics.is_empty());
}

/// Every path of the tree, depth first. The renderer keys node state by
/// path, so two nodes sharing one would share their state.
fn all_paths(node: &ValidNode<Icon>) -> Vec<String> {
    let mut paths = vec![node.path.clone()];
    if let ValidKind::Stack { children, .. } = &node.kind {
        for child in children {
            paths.extend(all_paths(child));
        }
    }
    paths
}

fn assert_distinct(paths: &[String]) {
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        assert!(seen.insert(path), "{path} names two nodes: {paths:?}");
    }
}

/// A container with `count` leaf children, the one at position
/// `keyed_at` keyed `key`.
fn container_with_a_keyed_child(count: usize, keyed_at: usize, key: &str) -> Vec<WireNode> {
    let mut nodes = vec![stack((1..=count as u32).collect())];
    nodes.extend((0..count).map(|position| {
        let leaf = text_node("x");
        if position == keyed_at {
            keyed(key, leaf)
        } else {
            leaf
        }
    }));
    nodes
}

#[test]
fn the_cut_row_of_the_root_has_a_path_no_key_can_take() {
    let checked = accepted(&tree(container_with_a_keyed_child(258, 1, "more")));
    let kids = children(&checked.value);
    assert_eq!(kids[1].path, "/more");
    assert_eq!(kids[256].path, "/#more");
    assert_distinct(&all_paths(&checked.value));
}

#[test]
fn the_cut_row_below_the_root_is_named_below_its_container() {
    let mut nodes = vec![stack(vec![1])];
    let mut inner = container_with_a_keyed_child(258, 1, "more");
    for node in &mut inner {
        for child in &mut node.children {
            *child += 1;
        }
    }
    inner[0].key = Some("box".into());
    nodes.extend(inner);
    let checked = accepted(&tree(nodes));
    let paths = all_paths(&checked.value);
    assert!(paths.contains(&"/box/more".to_owned()), "{paths:?}");
    assert!(paths.contains(&"/box/#more".to_owned()), "{paths:?}");
    assert_distinct(&paths);
}

#[test]
fn a_key_spelled_hash_more_stays_apart_from_the_cut_row() {
    let checked = accepted(&tree(container_with_a_keyed_child(258, 1, "#more")));
    let kids = children(&checked.value);
    assert_eq!(kids[1].path, "/%23more");
    assert_eq!(kids[256].path, "/#more");
    assert_distinct(&all_paths(&checked.value));
}

#[test]
fn the_text_of_the_whole_tree_is_capped_at_two_mebibytes() {
    let chunk = "a".repeat(1024 * 1024);
    let mut wire = tree(vec![
        stack(vec![1, 2]),
        text_node(&chunk),
        text_node(&chunk),
    ]);
    assert_eq!(refusal(&wire), RefusalKind::TooMuchText);
    wire.nodes[2] = text_node(&chunk[..1024 * 1024 - 1000]);
    accepted(&wire);
}

#[test]
fn every_string_byte_counts_toward_the_text_cap() {
    let big = "k".repeat(600);
    let nodes: Vec<WireNode> = std::iter::once(stack((1..2000u32).collect()))
        .chain((1..2000).map(|_| {
            let mut leaf = node("ts.divider", vec![], vec![]);
            leaf.props.push(t(&big, &big));
            leaf
        }))
        .collect();
    assert_eq!(refusal(&tree(nodes)), RefusalKind::TooMuchText);
}

#[test]
fn a_huge_key_is_refused_before_it_is_cleaned() {
    let mut wire = tree(vec![text_node("a")]);
    wire.nodes[0].key = Some("k".repeat(1024 * 1024));
    assert_eq!(refusal(&wire), RefusalKind::KeyTooLong);
    wire.nodes[0].key = Some("k".repeat(513));
    assert_eq!(refusal(&wire), RefusalKind::KeyTooLong);
}

#[test]
fn a_kind_over_64_bytes_is_refused() {
    let wire = tree(vec![node(&"k".repeat(65), vec![], vec![])]);
    assert_eq!(refusal(&wire), RefusalKind::KindTooLong);
}

#[test]
fn a_node_with_more_than_64_properties_is_refused() {
    let props: Vec<Prop> = (0..65).map(|n| t(&format!("p{n}"), "x")).collect();
    let wire = tree(vec![node("ts.divider", props, vec![])]);
    assert_eq!(refusal(&wire), RefusalKind::TooManyProperties);
    let many: Vec<Prop> = (0..100_000).map(|n| t(&format!("p{n}"), "x")).collect();
    assert_eq!(
        refusal(&tree(vec![node("ts.divider", many, vec![])])),
        RefusalKind::TooManyProperties
    );
    let at_cap: Vec<Prop> = (0..64).map(|n| t(&format!("p{n}"), "x")).collect();
    accepted(&tree(vec![node("ts.divider", at_cap, vec![])]));
}

#[test]
fn list_properties_are_capped_at_4096_elements() {
    for value in [
        Value::Ints(vec![0; 4097]),
        Value::Floats(vec![0.0; 4097]),
        Value::Texts(vec![String::new(); 4097]),
    ] {
        let wire = tree(vec![node("ts.divider", vec![p("list", value)], vec![])]);
        assert_eq!(refusal(&wire), RefusalKind::ListTooLong);
    }
    let ok = tree(vec![node(
        "ts.divider",
        vec![p("list", Value::Ints(vec![0; 4096]))],
        vec![],
    )]);
    accepted(&ok);
}

/// A stack of `lists` dividers, each holding a list of `elements` empty
/// strings: no text bytes, many elements.
fn empty_lists(lists: usize, elements: usize) -> WireTree {
    let mut nodes = vec![stack((1..=lists as u32).collect())];
    nodes.extend((0..lists).map(|_| {
        node(
            "ts.divider",
            vec![p("list", Value::Texts(vec![String::new(); elements]))],
            vec![],
        )
    }));
    tree(nodes)
}

#[test]
fn the_list_elements_of_a_whole_tree_are_capped_at_16384() {
    // Every list is within its own cap and empty strings cost no text
    // bytes, so only the total stops a tree of a million empty facts.
    assert_eq!(
        refusal(&empty_lists(5, 4_096)),
        RefusalKind::TooManyListElements
    );
    accepted(&empty_lists(4, 4_096));
    let mut one_more = empty_lists(4, 4_096);
    one_more.props.push(p("list", Value::Ints(vec![0])));
    assert_eq!(refusal(&one_more), RefusalKind::TooManyListElements);
}

/// A facts node of `count` text facts.
fn facts_node(count: usize) -> WireTree {
    tree(vec![node(
        "ts.facts",
        vec![
            p(
                "labels",
                Value::Texts((0..count).map(|n| format!("label {n}")).collect()),
            ),
            p(
                "values",
                Value::Texts((0..count).map(|n| format!("value {n}")).collect()),
            ),
        ],
        vec![],
    )])
}

#[test]
fn a_facts_node_keeps_64_facts_and_reports_the_cut() {
    let checked = accepted(&facts_node(65));
    let ValidKind::Facts { facts } = &checked.value.kind else {
        panic!("expected facts");
    };
    assert_eq!(facts.len(), 64);
    assert_eq!(facts[63].0, "label 63");
    assert_eq!(kinds_of(&checked), [DiagnosticKind::FactsCut]);

    let at_cap = accepted(&facts_node(64));
    assert!(at_cap.diagnostics.is_empty(), "{:?}", at_cap.diagnostics);
}

// --- text cleaning and repairs ----------------------------------------

#[test]
fn control_bidi_and_invisible_characters_leave_text_and_keys() {
    let mut wire = tree(vec![node(
        "ts.badge",
        vec![t("label", "a\u{7}b\u{202e}c\u{200b}d")],
        vec![],
    )]);
    wire.nodes[0].key = Some("k\u{0}1\u{202e}".into());
    let checked = accepted(&wire);
    assert_eq!(checked.value.key.as_deref(), Some("k1"));
    let ValidKind::Badge { label, .. } = &checked.value.kind else {
        panic!("expected a badge");
    };
    assert_eq!(label, "abcd");
}

#[test]
fn block_text_keeps_newlines_and_one_line_text_loses_them() {
    let wire = tree(vec![
        stack(vec![1, 2]),
        text_node("a\nb\tc"),
        node("ts.badge", vec![t("label", "a\nb")], vec![]),
    ]);
    let checked = accepted(&wire);
    let kids = children(&checked.value);
    assert_eq!(content_of(&kids[0]), "a\nb\tc");
    let ValidKind::Badge { label, .. } = &kids[1].kind else {
        panic!("expected a badge");
    };
    assert_eq!(label, "ab");
}

#[test]
fn one_line_text_is_cut_at_256_graphemes_with_an_ellipsis() {
    let long = "é".repeat(300);
    let wire = tree(vec![node("ts.badge", vec![t("label", &long)], vec![])]);
    let checked = accepted(&wire);
    let ValidKind::Badge { label, .. } = &checked.value.kind else {
        panic!("expected a badge");
    };
    assert_eq!(label.chars().count(), 256);
    assert!(label.ends_with('…'));
    assert_eq!(kinds_of(&checked), [DiagnosticKind::TextCut]);

    let exact = tree(vec![node(
        "ts.badge",
        vec![t("label", &"é".repeat(256))],
        vec![],
    )]);
    let checked = accepted(&exact);
    assert!(checked.diagnostics.is_empty());
}

#[test]
fn block_text_is_cut_at_128000_characters_with_a_count() {
    let wire = tree(vec![text_node(&"a".repeat(130_000))]);
    let checked = accepted(&wire);
    let content = content_of(&checked.value);
    assert!(content.starts_with(&"a".repeat(128_000)));
    assert!(content.ends_with("… 2000 more characters"));
    assert_eq!(
        content.chars().count(),
        128_000 + "… 2000 more characters".chars().count()
    );
    assert_eq!(kinds_of(&checked), [DiagnosticKind::TextCut]);
}

#[test]
fn highlights_outside_the_text_are_dropped() {
    let wire = tree(vec![node(
        "ts.text",
        vec![
            t("text", "abc"),
            p("highlights", Value::Ints(vec![0, 2, 3, -1, 99])),
        ],
        vec![],
    )]);
    let checked = accepted(&wire);
    let ValidKind::Text { highlights, .. } = &checked.value.kind else {
        panic!("expected a text");
    };
    assert_eq!(highlights, &[0, 2]);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::HighlightsDropped]);
}

#[test]
fn a_fraction_that_is_not_finite_or_out_of_range_is_clamped() {
    let cases = [
        (f64::NAN, 0.0),
        (f64::INFINITY, 1.0),
        (f64::NEG_INFINITY, 0.0),
        (2.0, 1.0),
        (-0.5, 0.0),
        (0.25, 0.25),
    ];
    for (given, expected) in cases {
        let wire = tree(vec![node(
            "ts.progress",
            vec![t("label", "x"), p("fraction", Value::Float(given))],
            vec![],
        )]);
        let checked = accepted(&wire);
        let ValidKind::Progress { fraction, .. } = &checked.value.kind else {
            panic!("expected a progress");
        };
        assert_eq!(*fraction, Some(expected), "given {given}");
        let repaired = !(0.0..=1.0).contains(&given);
        assert_eq!(!checked.diagnostics.is_empty(), repaired, "given {given}");
    }
}

#[test]
fn a_time_outside_the_calendar_drops_the_node_or_the_fact() {
    for seconds in [i64::MIN, i64::MAX, -1, 253_402_300_800] {
        let wire = tree(vec![
            stack(vec![1]),
            node(
                "ts.time",
                vec![p("unix-seconds", Value::Int(seconds))],
                vec![],
            ),
        ]);
        let checked = accepted(&wire);
        assert!(children(&checked.value).is_empty(), "seconds {seconds}");
        assert_eq!(kinds_of(&checked), [DiagnosticKind::TimeOutOfRange]);

        let facts = tree(vec![node(
            "ts.facts",
            vec![
                p("labels", Value::Texts(vec!["a".into(), "b".into()])),
                p("kinds", Value::Texts(vec!["text".into(), "date".into()])),
                p(
                    "values",
                    Value::Texts(vec!["x".into(), seconds.to_string()]),
                ),
            ],
            vec![],
        )]);
        let checked = accepted(&facts);
        let ValidKind::Facts { facts } = &checked.value.kind else {
            panic!("expected facts");
        };
        assert_eq!(facts.len(), 1, "seconds {seconds}");
        assert_eq!(kinds_of(&checked), [DiagnosticKind::TimeOutOfRange]);
    }
    for seconds in [0, 253_402_300_799] {
        let wire = tree(vec![node(
            "ts.time",
            vec![p("unix-seconds", Value::Int(seconds))],
            vec![],
        )]);
        assert!(accepted(&wire).diagnostics.is_empty(), "seconds {seconds}");
    }
}

#[test]
fn max_lines_below_one_is_dropped() {
    for (given, expected, diagnosed) in [(0, None, true), (-3, None, true), (2, Some(2), false)] {
        let wire = tree(vec![node(
            "ts.text",
            vec![t("text", "a"), p("max-lines", Value::Int(given))],
            vec![],
        )]);
        let checked = accepted(&wire);
        let ValidKind::Text { max_lines, .. } = &checked.value.kind else {
            panic!("expected a text");
        };
        assert_eq!(*max_lines, expected, "given {given}");
        assert_eq!(!checked.diagnostics.is_empty(), diagnosed);
    }
}

// --- keys --------------------------------------------------------------

#[test]
fn a_key_that_is_empty_or_too_long_after_cleaning_drops_its_node() {
    let keys = ["\u{200b}", "", &"k".repeat(129)];
    for key in keys {
        let wire = tree(vec![
            stack(vec![1, 2]),
            keyed(key, text_node("dropped")),
            text_node("kept"),
        ]);
        let checked = accepted(&wire);
        let kids = children(&checked.value);
        assert_eq!(kids.len(), 1, "key {key:?}");
        assert_eq!(content_of(&kids[0]), "kept");
        assert_eq!(kinds_of(&checked), [DiagnosticKind::KeyRejected]);
    }
    let edge = tree(vec![
        stack(vec![1]),
        keyed(&"k".repeat(128), text_node("kept")),
    ]);
    assert_eq!(children(&accepted(&edge).value).len(), 1);
}

#[test]
fn a_duplicate_sibling_key_drops_the_later_sibling() {
    let wire = tree(vec![
        stack(vec![1, 2, 3]),
        keyed("a", text_node("first")),
        keyed("a", text_node("second")),
        keyed("b", text_node("third")),
    ]);
    let checked = accepted(&wire);
    let contents: Vec<&str> = children(&checked.value).iter().map(content_of).collect();
    assert_eq!(contents, ["first", "third"]);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::DuplicateKey]);
}

#[test]
fn equal_keys_in_different_containers_do_not_collide() {
    let wire = tree(vec![
        stack(vec![1, 3]),
        keyed("row", stack(vec![2])),
        keyed("x", text_node("a")),
        keyed("row2", stack(vec![4])),
        keyed("x", text_node("b")),
    ]);
    let checked = accepted(&wire);
    assert!(checked.diagnostics.is_empty());
    let rows = children(&checked.value);
    assert_eq!(content_of(&children(&rows[0])[0]), "a");
    assert_eq!(content_of(&children(&rows[1])[0]), "b");
}

#[test]
fn paths_join_keys_and_child_indexes() {
    let wire = tree(vec![
        stack(vec![1, 3]),
        keyed("card", stack(vec![2])),
        text_node("a"),
        text_node("b"),
    ]);
    let checked = accepted(&wire);
    let kids = children(&checked.value);
    assert_eq!(checked.value.path, "/");
    assert_eq!(kids[0].path, "/card");
    assert_eq!(children(&kids[0])[0].path, "/card/#0");
    assert_eq!(kids[1].path, "/#1");
}

/// The renderer keys a node's state (a time label, a badge) by its path,
/// so two nodes of one tree never share a path, whatever their keys say.
#[test]
fn a_key_never_spells_the_path_of_another_node() {
    let wire = tree(vec![
        stack(vec![1, 2, 3, 4, 5]),
        // Position 0, without a key.
        text_node("unkeyed"),
        // Keys that spell a position, a nested path and a path segment.
        keyed("0", text_node("zero")),
        keyed("#0", text_node("hash zero")),
        keyed("card/0", text_node("slash")),
        keyed("card", stack(vec![6])),
        text_node("nested"),
    ]);
    let checked = accepted(&wire);
    let kids = children(&checked.value);
    let mut paths: Vec<&str> = kids.iter().map(|kid| kid.path.as_str()).collect();
    paths.push(&children(&kids[4])[0].path);
    let mut distinct = paths.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), paths.len(), "{paths:?}");
}

// --- vocabulary --------------------------------------------------------

#[test]
fn an_unknown_property_is_ignored_with_a_diagnostic() {
    let wire = tree(vec![node(
        "ts.text",
        vec![t("text", "a"), t("sparkle", "yes")],
        vec![],
    )]);
    let checked = accepted(&wire);
    assert_eq!(content_of(&checked.value), "a");
    assert_eq!(kinds_of(&checked), [DiagnosticKind::UnknownProperty]);
}

#[test]
fn a_property_with_the_wrong_value_type_is_dropped_with_a_diagnostic() {
    let wire = tree(vec![node(
        "ts.text",
        vec![t("text", "a"), p("style", Value::Int(3))],
        vec![],
    )]);
    let checked = accepted(&wire);
    let ValidKind::Text { style, .. } = &checked.value.kind else {
        panic!("expected a text");
    };
    assert_eq!(*style, TextStyle::Body);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::WrongPropertyType]);
}

#[test]
fn a_name_outside_the_closed_set_of_a_property_is_dropped_with_a_diagnostic() {
    let wire = tree(vec![node("ts.stack", vec![t("gap", "huge")], vec![])]);
    let checked = accepted(&wire);
    let ValidKind::Stack { gap, .. } = &checked.value.kind else {
        panic!("expected a stack");
    };
    assert_eq!(*gap, Gap::Small);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::BadPropertyValue]);
}

#[test]
fn a_property_given_twice_keeps_the_first() {
    let wire = tree(vec![node(
        "ts.text",
        vec![t("text", "a"), t("text", "b")],
        vec![],
    )]);
    let checked = accepted(&wire);
    assert_eq!(content_of(&checked.value), "a");
    assert_eq!(kinds_of(&checked), [DiagnosticKind::DuplicateProperty]);
}

#[test]
fn a_missing_required_property_drops_the_node() {
    let wire = tree(vec![stack(vec![1]), node("ts.text", vec![], vec![])]);
    let checked = accepted(&wire);
    assert!(children(&checked.value).is_empty());
    assert_eq!(kinds_of(&checked), [DiagnosticKind::MissingProperty]);
}

#[test]
fn a_root_that_cannot_be_used_refuses_the_tree() {
    let wire = tree(vec![node("ts.text", vec![], vec![])]);
    assert_eq!(refusal(&wire), RefusalKind::RootUnusable);
    let unknown = tree(vec![node("x.unknown", vec![], vec![])]);
    assert_eq!(refusal(&unknown), RefusalKind::RootUnusable);
    let bad_key = tree(vec![keyed("\u{200b}", text_node("a"))]);
    assert_eq!(refusal(&bad_key), RefusalKind::RootUnusable);
}

#[test]
fn an_unknown_kind_is_dropped_with_a_diagnostic() {
    let wire = tree(vec![stack(vec![1]), node("x.sparkline", vec![], vec![])]);
    let checked = accepted(&wire);
    assert!(children(&checked.value).is_empty());
    assert_eq!(kinds_of(&checked), [DiagnosticKind::UnknownKind]);
}

#[test]
fn an_unusable_node_takes_its_fallback() {
    let mut unknown = node("x.sparkline", vec![], vec![]);
    unknown.props.push(p("fallback", Value::Nodes(vec![2])));
    let wire = tree(vec![stack(vec![1]), unknown, text_node("plain")]);
    let checked = accepted(&wire);
    let kids = children(&checked.value);
    assert_eq!(kids.len(), 1);
    assert_eq!(content_of(&kids[0]), "plain");
}

/// A table whose root is the first of `hops` unknown nodes, each falling
/// back to the next, and whose last node is a text.
fn fallback_chain(hops: usize) -> WireTree {
    let mut nodes: Vec<WireNode> = (0..hops)
        .map(|hop| {
            node(
                "x.future",
                vec![p("fallback", Value::Nodes(vec![hop as u32 + 1]))],
                vec![],
            )
        })
        .collect();
    nodes.push(text_node("plain"));
    tree(nodes)
}

#[test]
fn a_short_fallback_chain_resolves_to_its_last_usable_node() {
    let checked = accepted(&fallback_chain(3));
    assert_eq!(content_of(&checked.value), "plain");
    assert_eq!(
        kinds_of(&checked),
        [DiagnosticKind::UnknownKind; 3],
        "each hop is reported"
    );
}

/// A guest can fill the whole node table with one fallback chain. Each hop
/// counts as a level, so the chain is refused at the depth cap instead of
/// recursing once per node on a thread with a small stack.
#[test]
fn a_fallback_chain_past_the_depth_cap_is_refused_on_a_small_stack() {
    let wire = fallback_chain(1_999);
    assert_eq!(wire.nodes.len(), 2_000, "the chain fills the node cap");
    let refused = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || run(&wire).map(|_| ()).map_err(|refusal| refusal.kind))
        .expect("the thread starts")
        .join()
        .expect("the validator returns instead of overflowing its stack");
    assert_eq!(refused, Err(RefusalKind::TooDeep));
}

#[test]
fn a_fallback_chain_counts_like_nesting_against_the_depth_cap() {
    // 23 hops put the text at depth 24, as deep as nesting may go.
    let checked = accepted(&fallback_chain(23));
    assert_eq!(content_of(&checked.value), "plain");
    assert_eq!(
        refusal(&fallback_chain(24)),
        RefusalKind::TooDeep,
        "one hop more crosses the cap"
    );
}

#[test]
fn a_required_node_that_is_unusable_refuses_the_tree() {
    let mut unknown = node(
        "x.sparkline",
        vec![p("required", Value::Flag(true))],
        vec![],
    );
    unknown.props.push(t("anything", "x"));
    let wire = tree(vec![stack(vec![1]), unknown]);
    assert_eq!(refusal(&wire), RefusalKind::RequiredNodeUnusable);
}

#[test]
fn a_node_that_needs_a_newer_ui_level_is_unusable() {
    let newer = node(
        "ts.text",
        vec![t("text", "a"), p("requires-ui", Value::Int(2))],
        vec![],
    );
    let wire = tree(vec![stack(vec![1]), newer]);
    let checked = accepted(&wire);
    assert!(children(&checked.value).is_empty());
    assert_eq!(kinds_of(&checked), [DiagnosticKind::UnusableKind]);

    let same = node(
        "ts.text",
        vec![t("text", "a"), p("requires-ui", Value::Int(1))],
        vec![],
    );
    assert_eq!(
        children(&accepted(&tree(vec![stack(vec![1]), same])).value).len(),
        1
    );
}

#[test]
fn diagnostics_are_kept_up_to_a_cap_and_counted_beyond_it() {
    let mut nodes = vec![stack((1..=200u32).collect())];
    nodes.extend((0..200).map(|_| node("x.unknown", vec![], vec![])));
    let checked = accepted(&tree(nodes));
    assert_eq!(checked.diagnostics.len(), 16);
    assert_eq!(checked.omitted, 200 - 16);
}

// --- a tree from every builder -----------------------------------------

#[test]
fn a_tree_from_every_builder_decodes_with_no_diagnostics() {
    let content: ui::Node<Never> = ui::vstack()
        .gap(Gap::Large)
        .align(ui::Align::Center)
        .key("all")
        .child(
            ui::text("Title")
                .title()
                .accent()
                .highlights(vec![0, 1])
                .max_lines(2)
                .key("title"),
        )
        .child(ui::icon(Icon::Emoji("x".into())).small().success())
        .child(ui::badge("New").warning())
        .child(ui::facts([
            ("Name", FactValue::from("Ada")),
            ("Seen", FactValue::from(ui::time(100).date_time())),
        ]))
        .child(ui::progress("Disk").fraction(0.5))
        .child(ui::progress("Wait"))
        .child(ui::time(5).date())
        .child(ui::divider())
        .child(ui::spacer())
        .into();
    let checked = accepted(&content.encode());
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    assert_eq!(checked.value.key.as_deref(), Some("all"));
    let kids = children(&checked.value);
    assert_eq!(kids.len(), 9);

    let ValidKind::Text {
        content,
        style,
        tone,
        highlights,
        max_lines,
    } = &kids[0].kind
    else {
        panic!("expected a text");
    };
    assert_eq!(content, "Title");
    assert_eq!(*style, TextStyle::Title);
    assert_eq!(*tone, Tone::Accent);
    assert_eq!(highlights, &[0, 1]);
    assert_eq!(*max_lines, Some(2));
    assert_eq!(kids[0].path, "/all/title");

    let ValidKind::Icon {
        icon, size, tone, ..
    } = &kids[1].kind
    else {
        panic!("expected an icon");
    };
    assert_eq!(icon, &Some(Icon::Emoji("x".into())));
    assert_eq!(*size, ui::IconSize::Small);
    assert_eq!(*tone, Tone::Success);

    let ValidKind::Facts { facts } = &kids[3].kind else {
        panic!("expected facts");
    };
    assert_eq!(facts[0], ("Name".to_owned(), FactValue::Text("Ada".into())));
    assert_eq!(
        facts[1],
        (
            "Seen".to_owned(),
            FactValue::Time {
                unix_seconds: 100,
                style: ui::TimeStyle::DateTime
            }
        )
    );

    let ValidKind::Progress { fraction, .. } = &kids[4].kind else {
        panic!("expected a progress");
    };
    assert_eq!(*fraction, Some(0.5));
    let ValidKind::Progress { fraction, .. } = &kids[5].kind else {
        panic!("expected a progress");
    };
    assert_eq!(*fraction, None);
    assert!(matches!(
        kids[6].kind,
        ValidKind::Time {
            unix_seconds: 5,
            style: ui::TimeStyle::Date
        }
    ));
    assert!(matches!(kids[7].kind, ValidKind::Divider));
    assert!(matches!(kids[8].kind, ValidKind::Spacer));
}

#[test]
fn every_icon_kind_decodes() {
    for icon in [
        Icon::HeroIcon("heroicons:bolt".into()),
        Icon::DataUrl("data:x".into()),
        Icon::AssetIcon("a.png".into()),
        Icon::Emoji("x".into()),
        Icon::AppIcon("com.x".into()),
    ] {
        let node: ui::Node<Never> = ui::icon(icon.clone()).into();
        let checked = accepted(&node.encode());
        let ValidKind::Icon { icon: decoded, .. } = &checked.value.kind else {
            panic!("expected an icon");
        };
        assert_eq!(decoded, &Some(icon));
    }
    let unknown = tree(vec![node(
        "ts.icon",
        vec![t("icon-kind", "cursor"), t("icon", "x")],
        vec![],
    )]);
    assert_eq!(refusal(&unknown), RefusalKind::RootUnusable);
}

#[test]
fn facts_with_unequal_lists_use_the_shortest_and_say_so() {
    let wire = tree(vec![node(
        "ts.facts",
        vec![
            p(
                "labels",
                Value::Texts(vec!["a".into(), "b".into(), "c".into()]),
            ),
            p("values", Value::Texts(vec!["1".into(), "2".into()])),
        ],
        vec![],
    )]);
    let checked = accepted(&wire);
    let ValidKind::Facts { facts } = &checked.value.kind else {
        panic!("expected facts");
    };
    assert_eq!(facts.len(), 2);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::FactsMismatch]);
}

// --- fuzz --------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*: enough spread for table shapes, and a fixed seed
        // makes every failure reproducible.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

fn random_table(rng: &mut Rng) -> WireTree {
    let len = 1 + rng.below(12);
    let kinds = [
        "ts.stack",
        "ts.text",
        "ts.badge",
        "ts.divider",
        "x.unknown",
        "ts.progress",
    ];
    let mut nodes: Vec<WireNode> = (0..len)
        .map(|_| {
            let mut node = node(kinds[rng.below(kinds.len())], vec![], vec![]);
            if rng.below(2) == 0 {
                node.props.push(t("text", "x"));
                node.props.push(t("label", "x"));
            }
            if rng.below(8) == 0 {
                node.key = Some(["a", "b", "", "\u{200b}"][rng.below(4)].to_owned());
            }
            node
        })
        .collect();
    // A forest first, so most tables are valid; then a mutation now and
    // then, with indexes drawn past the table end.
    for index in 1..len {
        let parent = rng.below(index);
        nodes[parent].children.push(index as u32);
    }
    if rng.below(3) == 0 {
        let at = rng.below(len);
        nodes[at].children.push(rng.below(len + 2) as u32);
    }
    if rng.below(6) == 0 {
        let at = rng.below(len);
        let target = rng.below(len + 2) as u32;
        nodes[at]
            .props
            .push(p("fallback", Value::Nodes(vec![target])));
    }
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

fn breaks_a_wire_rule(wire: &WireTree) -> bool {
    if wire.nodes.is_empty() {
        return true;
    }
    let mut referenced = vec![0usize; wire.nodes.len()];
    for (index, node) in wire.nodes.iter().enumerate() {
        let refs = node
            .children
            .iter()
            .copied()
            .chain(node.props.iter().flat_map(|prop| match &prop.value {
                Value::Nodes(nodes) => nodes.clone(),
                _ => Vec::new(),
            }));
        for reference in refs {
            let reference = reference as usize;
            if reference >= wire.nodes.len() || reference <= index {
                return true;
            }
            referenced[reference] += 1;
        }
    }
    referenced[0] != 0 || referenced.iter().skip(1).any(|&count| count != 1)
}

#[test]
fn random_tables_never_panic_and_a_rule_breaking_table_is_never_accepted() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut accepted_count = 0;
    for _ in 0..20_000 {
        let wire = random_table(&mut rng);
        let result = model::validate_content(&wire, &Caps::HOST);
        if breaks_a_wire_rule(&wire) {
            assert!(
                result.is_err(),
                "accepted a table that breaks a wire rule: {wire:?}"
            );
        } else if result.is_ok() {
            accepted_count += 1;
        }
    }
    assert!(
        accepted_count > 100,
        "the generator made too few valid tables: {accepted_count}"
    );
}

#[test]
fn mapping_icons_drops_the_ones_the_resolver_refuses_and_keeps_the_nodes() {
    let content: ui::Node<Never> = ui::vstack()
        .child(ui::icon(Icon::Emoji("keep".into())))
        .child(ui::icon(Icon::AssetIcon("../escape.png".into())))
        .into();
    let checked = accepted(&content.encode());
    let mapped = checked.value.map_icons(&mut |icon| match icon {
        Icon::AssetIcon(_) => None,
        Icon::Emoji(text) => Some(text.len()),
        _ => None,
    });
    let kids = match &mapped.kind {
        ValidKind::Stack { children, .. } => children,
        other => panic!("expected a stack, got {other:?}"),
    };
    assert!(matches!(
        &kids[0].kind,
        ValidKind::Icon { icon: Some(4), .. }
    ));
    assert!(matches!(&kids[1].kind, ValidKind::Icon { icon: None, .. }));
}

#[test]
fn mapping_highlights_rewrites_the_offsets_of_every_text_and_keeps_the_tree() {
    let content: ui::Node<Never> = ui::vstack()
        .child(ui::text("ab").highlights(vec![0, 1]))
        .child(
            ui::hstack()
                .child(ui::badge("not a text"))
                .child(ui::text("cde").key("deep").highlights(vec![2])),
        )
        .into();
    let checked = accepted(&content.encode());
    let before = checked.value.clone();
    let mut seen = Vec::new();
    let mapped = checked.value.map_highlights(&mut |text, offsets| {
        seen.push((text.to_owned(), offsets.clone()));
        offsets.into_iter().map(|offset| offset + 10).collect()
    });

    assert_eq!(
        seen,
        [("ab".to_owned(), vec![0, 1]), ("cde".to_owned(), vec![2])],
        "each text once, depth first, with its own offsets"
    );
    let outer = children(&mapped);
    let inner = children(&outer[1]);
    let highlights = |node: &ValidNode<Icon>| match &node.kind {
        ValidKind::Text { highlights, .. } => highlights.clone(),
        other => panic!("expected a text, got {other:?}"),
    };
    assert_eq!(highlights(&outer[0]), [10, 11]);
    assert_eq!(highlights(&inner[1]), [12]);
    assert_eq!(
        (inner[1].key(), inner[1].path()),
        (Some("deep"), "/#1/deep")
    );
    assert_eq!(
        inner[0],
        children(&children(&before)[1])[0],
        "a badge stays"
    );
}

#[test]
fn the_host_opens_at_most_200_markdown_links_per_tree() {
    // The launcher's Tab walk has room for 256 stops, its own among them.
    assert_eq!(Caps::HOST.markdown_links(), 200);
}

// --- refusal texts -----------------------------------------------------
//
// The texts reach the gadget's console, so each names a place in the
// gadget's own tree and the cause, not a row of the wire table.

fn detail_of(wire: &WireTree) -> String {
    match run(wire) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal.detail,
    }
}

/// The path of node `index` in `chain`: every node is the first child of
/// the one before.
fn chain_path(index: usize) -> String {
    match index {
        0 => "/".to_owned(),
        _ => format!("/{}", vec!["#0"; index].join("/")),
    }
}

#[test]
fn a_too_deep_refusal_names_where_the_nesting_goes_too_deep() {
    assert_eq!(
        detail_of(&chain(25)),
        format!(
            "{}: the content nests to depth 25, counting each fallback as a level, \
             the limit is 24",
            chain_path(23)
        )
    );
}

#[test]
fn a_too_deep_fallback_chain_names_the_place_it_stands_at() {
    assert_eq!(
        detail_of(&fallback_chain(24)),
        "/: the content nests to depth 25, counting each fallback as a level, the limit is 24"
    );
}

/// `nodes` followed by leaves up to a table of `count` nodes.
fn padded(mut nodes: Vec<WireNode>, count: usize) -> WireTree {
    while nodes.len() < count {
        nodes.push(text_node("x"));
    }
    tree(nodes)
}

const PAST_THE_LIMIT: &str = "node number 2001 of the table brings the tree past its limit, \
                              2001 nodes, the limit is 2000";

/// A root over `groups` containers that share 2001 - 1 - `groups` leaves
/// in runs of 223, so no container holds more children than the cap. The
/// last leaf is the node that crosses the limit.
fn broad(root_key: Option<&str>, last_group_key: Option<&str>) -> WireTree {
    const GROUPS: usize = 9;
    let leaves = 2001 - 1 - GROUPS;
    let mut root = stack((1..=GROUPS as u32).collect());
    root.key = root_key.map(str::to_owned);
    let mut nodes = vec![root];
    for group in 0..GROUPS {
        let first = GROUPS + 1 + group * 223;
        let last = (first + 223).min(GROUPS + 1 + leaves);
        let mut container = stack((first as u32..last as u32).collect());
        if group == GROUPS - 1 {
            container.key = last_group_key.map(str::to_owned);
        }
        nodes.push(container);
    }
    nodes.extend((0..leaves).map(|_| text_node("x")));
    tree(nodes)
}

#[test]
fn the_node_limit_refusal_names_the_node_that_crosses_it() {
    assert_eq!(
        detail_of(&broad(None, None)),
        format!("/#8/#206: {PAST_THE_LIMIT}")
    );
}

#[test]
fn the_node_limit_refusal_names_the_path_through_keyed_containers() {
    assert_eq!(
        detail_of(&broad(None, Some("results"))),
        format!("/results/#206: {PAST_THE_LIMIT}")
    );
    assert_eq!(
        detail_of(&broad(Some("app"), None)),
        format!("/app/#8/#206: {PAST_THE_LIMIT}")
    );
}

#[test]
fn a_node_past_the_cut_of_its_container_is_not_named() {
    // The walk keeps 256 children of a container; a node further along
    // has no path of its own.
    let table = |first: u32| {
        let mut nodes = vec![
            stack(vec![1, 2]),
            stack((first..=2000).collect()),
            stack((3..first).collect()),
        ];
        nodes.extend((3..2001).map(|_| text_node("x")));
        tree(nodes)
    };
    assert_eq!(
        detail_of(&table(1745)),
        format!("/#0/#255: {PAST_THE_LIMIT}"),
        "the 256th child is the last one the walk keeps"
    );
    assert_eq!(
        detail_of(&table(1744)),
        "2001 nodes, the limit is 2000",
        "the 257th is cut and replaced by a more row"
    );
}

#[test]
fn a_node_reached_through_a_property_is_named_by_its_referencing_node() {
    let mut holder = stack((2..=1999).collect());
    holder.props.push(p("extras", Value::Nodes(vec![2000])));
    let nodes = vec![stack(vec![1]), holder];
    assert_eq!(
        detail_of(&padded(nodes, 2001)),
        "/#0: node number 2001 of the table brings the tree past its limit, \
         2001 nodes, the limit is 2000"
    );
}

#[test]
fn a_table_over_the_limit_that_is_no_tree_is_refused_without_a_path() {
    let plain = "2001 nodes, the limit is 2000";
    let cases = [
        ("a reference past the table", vec![stack(vec![5000])]),
        (
            "a reference back to the root",
            vec![stack(vec![1]), stack(vec![0])],
        ),
        (
            "a node referred to twice",
            vec![stack(vec![1, 2]), stack(vec![2])],
        ),
        ("an orphan at the limit", vec![stack(vec![])]),
    ];
    for (name, nodes) in cases {
        let table = padded(nodes, 2001);
        assert_eq!(refusal(&table), RefusalKind::TooManyNodes, "{name}");
        assert_eq!(detail_of(&table), plain, "{name}");
    }
}

#[test]
fn a_deep_table_with_long_keys_is_refused_without_building_a_path() {
    // The table is no valid tree: 2000 levels with the longest raw keys.
    // The path would be megabytes long, so the text names none.
    let key = "%".repeat(512);
    let mut nodes: Vec<WireNode> = (0..2000u32)
        .map(|level| keyed(&key, stack(vec![level + 1])))
        .collect();
    nodes.push(text_node("x"));
    let detail = detail_of(&tree(nodes));
    assert_eq!(detail, "2001 nodes, the limit is 2000");
}

#[test]
fn a_long_path_is_cut_to_a_fixed_size() {
    // 20 levels of the longest raw keys, each 1 536 bytes once `%` is
    // escaped, with the last leaf crossing the limit.
    let key = "%".repeat(512);
    let spine = 20usize;
    let leaves_per_level = 99usize;
    let mut nodes = Vec::new();
    for level in 0..spine {
        let mut children: Vec<u32> = Vec::new();
        if level + 1 < spine {
            children.push(level as u32 + 1);
        }
        let first = spine + level * leaves_per_level;
        let count = if level + 1 == spine {
            2001 - first
        } else {
            leaves_per_level
        };
        children.extend((first..first + count).map(|leaf| leaf as u32));
        nodes.push(keyed(&key, stack(children)));
    }
    nodes.extend((spine..2001).map(|_| text_node("x")));
    let detail = detail_of(&tree(nodes));
    assert!(detail.len() < 1024, "{} bytes", detail.len());
    assert!(detail.starts_with("/%25%25"), "{detail}");
    assert!(
        detail.contains(&format!("\u{2026}: {PAST_THE_LIMIT}")),
        "{detail}"
    );
}

#[test]
fn a_required_node_of_an_unknown_kind_says_so() {
    let unknown = node(
        "x.sparkline",
        vec![p("required", Value::Flag(true))],
        vec![],
    );
    assert_eq!(
        detail_of(&tree(vec![stack(vec![1]), unknown])),
        "/#0: a required node is unusable: the kind \"x.sparkline\" is not known"
    );
}

#[test]
fn a_required_node_of_a_newer_level_names_the_level() {
    let newer = node(
        "ts.text",
        vec![
            t("text", "a"),
            p("requires-ui", Value::Int(2)),
            p("required", Value::Flag(true)),
        ],
        vec![],
    );
    assert_eq!(
        detail_of(&tree(vec![stack(vec![1]), newer])),
        "/#0: a required node is unusable: ts.text needs a newer vocabulary level than 1"
    );
}

#[test]
fn a_required_node_without_a_required_property_names_the_property() {
    let blank = node("ts.text", vec![p("required", Value::Flag(true))], vec![]);
    assert_eq!(
        detail_of(&tree(vec![stack(vec![1]), blank])),
        "/#0: a required node is unusable: ts.text needs the property \"text\""
    );
}

#[test]
fn a_line_limit_below_one_is_dropped_and_one_past_u32_saturates() {
    let max_lines = |given: i64| {
        let wire = tree(vec![node(
            "ts.text",
            vec![t("text", "x"), p("max-lines", Value::Int(given))],
            vec![],
        )]);
        let checked = accepted(&wire);
        let ValidKind::Text { max_lines, .. } = &checked.value.kind else {
            panic!("expected a text");
        };
        (*max_lines, kinds_of(&checked))
    };
    assert_eq!(max_lines(1), (Some(1), vec![]));
    assert_eq!(max_lines(i64::MAX), (Some(u32::MAX), vec![]));
    assert_eq!(max_lines(0), (None, vec![DiagnosticKind::BadPropertyValue]));
    assert_eq!(
        max_lines(-1),
        (None, vec![DiagnosticKind::BadPropertyValue])
    );
    assert_eq!(
        max_lines(i64::MIN),
        (None, vec![DiagnosticKind::BadPropertyValue])
    );
}

#[test]
fn highlight_offsets_past_u32_are_dropped() {
    let wire = tree(vec![node(
        "ts.text",
        vec![
            t("text", "abc"),
            p(
                "highlights",
                Value::Ints(vec![1, i64::MAX, i64::MIN, 4_294_967_296]),
            ),
        ],
        vec![],
    )]);
    let checked = accepted(&wire);
    let ValidKind::Text { highlights, .. } = &checked.value.kind else {
        panic!("expected a text");
    };
    assert_eq!(highlights, &[1]);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::HighlightsDropped]);
}
