// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the caps, the cleaning and the repairs of
//! [`model::validate_content`]. Every rule has a case that fails alone.
//! What the types refuse is tested in `decode_tests`; the cases here that
//! hand the validator text the types refuse pin that the refusal names the
//! field.

use crate::model::{
    Caps, Checked, DiagnosticKind, Icons, RefusalKind, Resolve, ValidKind, ValidNode,
    validate_content_with,
};
use crate::test_support::{
    content_json, content_refusal, content_result, json, refusal_of_content, valid_content,
    valid_content_of,
};
use torchsnap_gadget_ui::Never;
use torchsnap_gadget_ui::ui::{self, FactValue, Gap, Node, TextStyle, Tone};
use torchsnap_ui_kit::Icon;

fn text_node(content: &str) -> Node<Never> {
    ui::text(content).into()
}

fn keyed_text(key: &str, content: &str) -> Node<Never> {
    ui::text(content).key(key).into()
}

fn stack(children: impl IntoIterator<Item = Node<Never>>) -> Node<Never> {
    ui::vstack().children(children).into()
}

fn refusal(node: impl Into<Node<Never>>) -> RefusalKind {
    content_refusal(node).kind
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

fn label_of(node: &ValidNode<Icon>) -> &str {
    match &node.kind {
        ValidKind::Badge { label, .. } => label,
        other => panic!("expected a badge, got {other:?}"),
    }
}

// --- caps --------------------------------------------------------------

/// A root with `count - 1` text children: `count` nodes in all.
fn flat(count: usize) -> Node<Never> {
    stack((1..count).map(|_| text_node("x")))
}

#[test]
fn two_thousand_nodes_pass_and_one_more_is_refused() {
    assert_eq!(valid_content(flat(2000)).value.path, "/");
    assert_eq!(refusal(flat(2001)), RefusalKind::TooManyNodes);
}

/// A stack nested `depth` levels deep, the innermost one empty.
fn chain(depth: usize) -> Node<Never> {
    let mut node = stack([]);
    for _ in 1..depth {
        node = stack([node]);
    }
    node
}

#[test]
fn a_depth_of_24_passes_and_25_is_refused() {
    valid_content(chain(24));
    assert_eq!(refusal(chain(25)), RefusalKind::TooDeep);
}

#[test]
fn children_over_256_are_cut_with_a_more_row() {
    let checked = valid_content(flat(258));
    let kids = children(&checked.value);
    assert_eq!(kids.len(), 257);
    assert_eq!(content_of(&kids[256]), "... 1 more");
    assert_eq!(kids[255].path, "/#255");
    assert_eq!(kinds_of(&checked), [DiagnosticKind::ChildrenCut]);

    let exact = valid_content(flat(257));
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
fn container_with_a_keyed_child(count: usize, keyed_at: usize, key: &str) -> ui::Stack<Never> {
    ui::vstack().children((0..count).map(|position| {
        if position == keyed_at {
            keyed_text(key, "x")
        } else {
            text_node("x")
        }
    }))
}

#[test]
fn the_cut_row_of_the_root_has_a_path_no_key_can_take() {
    let checked = valid_content(container_with_a_keyed_child(258, 1, "more"));
    let kids = children(&checked.value);
    assert_eq!(kids[1].path, "/more");
    assert_eq!(kids[256].path, "/#more");
    assert_distinct(&all_paths(&checked.value));
}

#[test]
fn the_cut_row_below_the_root_is_named_below_its_container() {
    let inner = container_with_a_keyed_child(258, 1, "more").key("box");
    let checked = valid_content(stack([inner.into()]));
    let paths = all_paths(&checked.value);
    assert!(paths.contains(&"/box/more".to_owned()), "{paths:?}");
    assert!(paths.contains(&"/box/#more".to_owned()), "{paths:?}");
    assert_distinct(&paths);
}

#[test]
fn a_key_spelled_hash_more_stays_apart_from_the_cut_row() {
    let checked = valid_content(container_with_a_keyed_child(258, 1, "#more"));
    let kids = children(&checked.value);
    assert_eq!(kids[1].path, "/%23more");
    assert_eq!(kids[256].path, "/#more");
    assert_distinct(&all_paths(&checked.value));
}

#[test]
fn the_text_of_the_whole_tree_is_capped_at_two_mebibytes() {
    let chunk = "a".repeat(1024 * 1024);
    valid_content(stack([text_node(&chunk), text_node(&chunk)]));
    let one_byte_over = stack([text_node(&chunk), text_node(&chunk), text_node("x")]);
    assert_eq!(refusal(one_byte_over), RefusalKind::TooMuchText);
}

#[test]
fn every_string_byte_counts_toward_the_text_cap() {
    // Keys and badge labels, not texts: no kind is exempt. The 2 000
    // nodes hold 2.4 MB of strings, of which the walk would keep a few
    // hundred nodes' worth.
    let key = "k".repeat(500);
    let label = "l".repeat(700);
    let badges = (1..2000).map(|_| ui::badge(label.clone()).key(key.clone()).into());
    assert_eq!(refusal(stack(badges)), RefusalKind::TooMuchText);
}

#[test]
fn a_huge_key_is_refused_before_it_is_cleaned() {
    for length in [1024 * 1024, 513] {
        let wire = keyed_text(&"k".repeat(length), "a");
        let refusal = content_refusal(wire);
        assert_eq!(refusal.kind, RefusalKind::KeyTooLong, "{length} bytes");
        assert!(
            refusal.detail.contains(&format!("{length} bytes")),
            "{}",
            refusal.detail
        );
    }
    valid_content(keyed_text(&"k".repeat(128), "a"));
}

#[test]
fn list_properties_are_capped_at_4096_elements() {
    let facts = |count: usize| -> Node<Never> {
        ui::facts((0..count).map(|_| ("a", FactValue::from("b")))).into()
    };
    let highlights =
        |count: usize| -> Node<Never> { ui::text("x").highlights(vec![0; count]).into() };
    assert_eq!(refusal(facts(4097)), RefusalKind::ListTooLong);
    assert_eq!(refusal(highlights(4097)), RefusalKind::ListTooLong);
    valid_content(highlights(4096));
}

/// A stack of `lists` texts, each holding `elements` highlight offsets:
/// no text bytes to speak of, many list elements.
fn highlight_lists(lists: usize, elements: usize) -> ui::Stack<Never> {
    ui::vstack().children((0..lists).map(|_| ui::text("x").highlights(vec![0; elements])))
}

#[test]
fn the_list_elements_of_a_whole_tree_are_capped_at_16384() {
    // Every list is within its own cap, so only the total stops a tree
    // of a few thousand nodes that holds millions of offsets.
    assert_eq!(
        refusal(highlight_lists(5, 4_096)),
        RefusalKind::TooManyListElements
    );
    valid_content(highlight_lists(4, 4_096));
    let one_more = highlight_lists(4, 4_096).child(ui::text("x").highlights(vec![0]));
    assert_eq!(refusal(one_more), RefusalKind::TooManyListElements);
}

/// A facts node of `count` text facts.
fn facts_node(count: usize) -> Node<Never> {
    ui::facts((0..count).map(|n| (format!("label {n}"), FactValue::from(format!("value {n}")))))
        .into()
}

#[test]
fn a_facts_node_keeps_64_facts_and_reports_the_cut() {
    let checked = valid_content(facts_node(65));
    let ValidKind::Facts { facts } = &checked.value.kind else {
        panic!("expected facts");
    };
    assert_eq!(facts.len(), 64);
    assert_eq!(facts[63].0, "label 63");
    assert_eq!(kinds_of(&checked), [DiagnosticKind::FactsCut]);

    let at_cap = valid_content(facts_node(64));
    assert!(at_cap.diagnostics.is_empty(), "{:?}", at_cap.diagnostics);
}

// --- text cleaning and repairs ----------------------------------------

#[test]
fn control_bidi_and_invisible_characters_leave_text_and_keys() {
    let node = ui::badge("a\u{7}b\u{202e}c\u{200b}d").key("k\u{0}1\u{202e}");
    let checked = valid_content(node);
    assert_eq!(checked.value.key.as_deref(), Some("k1"));
    assert_eq!(label_of(&checked.value), "abcd");
}

#[test]
fn block_text_keeps_newlines_and_one_line_text_loses_them() {
    let checked = valid_content(stack([text_node("a\nb\tc"), ui::badge("a\nb").into()]));
    let kids = children(&checked.value);
    assert_eq!(content_of(&kids[0]), "a\nb\tc");
    assert_eq!(label_of(&kids[1]), "ab");
}

#[test]
fn one_line_text_is_cut_at_256_graphemes_with_an_ellipsis() {
    let checked = valid_content(ui::badge("é".repeat(300)));
    let label = label_of(&checked.value);
    assert_eq!(label.chars().count(), 256);
    assert!(label.ends_with('…'));
    assert_eq!(kinds_of(&checked), [DiagnosticKind::TextCut]);

    let exact = valid_content(ui::badge("é".repeat(256)));
    assert!(exact.diagnostics.is_empty());
}

#[test]
fn block_text_is_cut_at_128000_characters_with_a_count() {
    let checked = valid_content(text_node(&"a".repeat(130_000)));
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
    let checked = valid_content(ui::text("abc").highlights(vec![0, 2, 3, 99]));
    let ValidKind::Text { highlights, .. } = &checked.value.kind else {
        panic!("expected a text");
    };
    assert_eq!(highlights, &[0, 2]);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::HighlightsDropped]);
}

#[test]
fn a_fraction_out_of_range_is_clamped() {
    // JSON has no NaN and no infinity, so the ends of the range are the
    // finite values past it.
    let cases = [
        (2.0, 1.0),
        (-0.5, 0.0),
        (1e300, 1.0),
        (-1e300, 0.0),
        (0.25, 0.25),
    ];
    for (given, expected) in cases {
        let checked = valid_content(ui::progress("x").fraction(given));
        let ValidKind::Progress { fraction, .. } = &checked.value.kind else {
            panic!("expected a progress");
        };
        assert_eq!(*fraction, Some(expected), "given {given}");
        let repaired = !(0.0..=1.0).contains(&given);
        assert_eq!(!checked.diagnostics.is_empty(), repaired, "given {given}");
        if repaired {
            assert_eq!(kinds_of(&checked), [DiagnosticKind::FractionClamped]);
        }
    }
}

#[test]
fn a_time_outside_the_calendar_drops_the_node_or_the_fact() {
    for seconds in [i64::MIN, i64::MAX, -1, 253_402_300_800] {
        let checked = valid_content(stack([ui::time(seconds).into()]));
        assert!(children(&checked.value).is_empty(), "seconds {seconds}");
        assert_eq!(kinds_of(&checked), [DiagnosticKind::TimeOutOfRange]);

        let facts = ui::facts([
            ("a", FactValue::from("x")),
            ("b", FactValue::from(ui::time(seconds))),
        ]);
        let checked = valid_content(facts);
        let ValidKind::Facts { facts } = &checked.value.kind else {
            panic!("expected facts");
        };
        assert_eq!(facts.len(), 1, "seconds {seconds}");
        assert_eq!(kinds_of(&checked), [DiagnosticKind::TimeOutOfRange]);
    }
    for seconds in [0, 253_402_300_799] {
        let checked = valid_content(ui::time(seconds));
        assert!(checked.diagnostics.is_empty(), "seconds {seconds}");
    }
}

#[test]
fn max_lines_below_one_is_dropped() {
    for (given, expected, diagnosed) in [(0, None, true), (2, Some(2), false)] {
        let checked = valid_content(ui::text("a").max_lines(given));
        let ValidKind::Text { max_lines, .. } = &checked.value.kind else {
            panic!("expected a text");
        };
        assert_eq!(*max_lines, expected, "given {given}");
        assert_eq!(!checked.diagnostics.is_empty(), diagnosed);
    }
}

#[test]
fn a_line_limit_of_zero_is_dropped_and_the_largest_u32_is_kept() {
    let max_lines = |given: u32| {
        let checked = valid_content(ui::text("x").max_lines(given));
        let ValidKind::Text { max_lines, .. } = &checked.value.kind else {
            panic!("expected a text");
        };
        (*max_lines, kinds_of(&checked))
    };
    assert_eq!(max_lines(1), (Some(1), vec![]));
    assert_eq!(max_lines(u32::MAX), (Some(u32::MAX), vec![]));
    assert_eq!(max_lines(0), (None, vec![DiagnosticKind::BadPropertyValue]));
}

#[test]
fn a_line_limit_the_type_cannot_hold_refuses_with_its_path() {
    for given in [
        "-1",
        "4294967296",
        "9223372036854775807",
        "-9223372036854775808",
    ] {
        let tree = json(format!(
            r#"{{"kind":{{"ts.text":{{"text":"x","max-lines":{given}}}}}}}"#
        ));
        let refusal = refusal_of_content(&tree);
        assert_eq!(refusal.kind, RefusalKind::Decode, "{given}");
        assert!(
            refusal
                .detail
                .starts_with("content.kind.ts.text.max-lines: "),
            "{given}: {}",
            refusal.detail
        );
    }
}

#[test]
fn highlight_offsets_the_type_cannot_hold_refuse_with_their_place_in_the_list() {
    for (given, position) in [
        ("[1, 9223372036854775807]", 1),
        ("[1, -9223372036854775808]", 1),
        ("[1, 4294967296]", 1),
        ("[-1, 2]", 0),
    ] {
        let tree = json(format!(
            r#"{{"kind":{{"ts.text":{{"text":"abc","highlights":{given}}}}}}}"#
        ));
        let refusal = refusal_of_content(&tree);
        assert_eq!(refusal.kind, RefusalKind::Decode, "{given}");
        assert!(
            refusal
                .detail
                .starts_with(&format!("content.kind.ts.text.highlights[{position}]: ")),
            "{given}: {}",
            refusal.detail
        );
    }
}

// --- keys --------------------------------------------------------------

#[test]
fn a_key_that_is_empty_or_too_long_after_cleaning_drops_its_node() {
    let keys = ["\u{200b}", "", &"k".repeat(129)];
    for key in keys {
        let checked = valid_content(stack([keyed_text(key, "dropped"), text_node("kept")]));
        let kids = children(&checked.value);
        assert_eq!(kids.len(), 1, "key {key:?}");
        assert_eq!(content_of(&kids[0]), "kept");
        assert_eq!(kinds_of(&checked), [DiagnosticKind::KeyRejected]);
    }
    let edge = valid_content(stack([keyed_text(&"k".repeat(128), "kept")]));
    assert_eq!(children(&edge.value).len(), 1);
}

#[test]
fn a_root_whose_key_is_unusable_refuses_the_tree() {
    for key in ["\u{200b}", "", &"k".repeat(129)] {
        let refusal = content_refusal(keyed_text(key, "a"));
        assert_eq!(refusal.kind, RefusalKind::RootUnusable, "key {key:?}");
    }
}

#[test]
fn a_duplicate_sibling_key_drops_the_later_sibling() {
    let checked = valid_content(stack([
        keyed_text("a", "first"),
        keyed_text("a", "second"),
        keyed_text("b", "third"),
    ]));
    let contents: Vec<&str> = children(&checked.value).iter().map(content_of).collect();
    assert_eq!(contents, ["first", "third"]);
    assert_eq!(kinds_of(&checked), [DiagnosticKind::DuplicateKey]);
}

#[test]
fn equal_keys_in_different_containers_do_not_collide() {
    let checked = valid_content(stack([
        ui::vstack().key("row").child(keyed_text("x", "a")).into(),
        ui::vstack().key("row2").child(keyed_text("x", "b")).into(),
    ]));
    assert!(checked.diagnostics.is_empty());
    let rows = children(&checked.value);
    assert_eq!(content_of(&children(&rows[0])[0]), "a");
    assert_eq!(content_of(&children(&rows[1])[0]), "b");
}

#[test]
fn paths_join_keys_and_child_indexes() {
    let checked = valid_content(stack([
        ui::vstack().key("card").child(text_node("a")).into(),
        text_node("b"),
    ]));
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
    let checked = valid_content(stack([
        // Position 0, without a key.
        text_node("unkeyed"),
        // Keys that spell a position, a nested path and a path segment.
        keyed_text("0", "zero"),
        keyed_text("#0", "hash zero"),
        keyed_text("card/0", "slash"),
        ui::vstack().key("card").child(text_node("nested")).into(),
    ]));
    let kids = children(&checked.value);
    let mut paths: Vec<&str> = kids.iter().map(|kid| kid.path.as_str()).collect();
    paths.push(&children(&kids[4])[0].path);
    let mut distinct = paths.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), paths.len(), "{paths:?}");
}

// --- what the typed tree leaves to the validator ------------------------

#[test]
fn a_field_the_types_do_not_know_is_ignored_without_a_diagnostic() {
    let tree = json(r#"{"kind":{"ts.text":{"text":"a","sparkle":"yes"}}}"#);
    let checked = valid_content_of(&tree);
    assert_eq!(content_of(&checked.value), "a");
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn text_the_types_refuse_refuses_the_content_tree_with_the_field_named() {
    let cases = [
        // A text without its text.
        (
            r#"{"kind":{"ts.text":{}}}"#,
            "content.kind.ts.text: missing field `text`",
        ),
        // A value of the wrong type.
        (
            r#"{"kind":{"ts.text":{"text":"a","style":3}}}"#,
            "content.kind.ts.text.style: ",
        ),
        // A name outside the closed set.
        (
            r#"{"kind":{"ts.stack":{"gap":"huge"}}}"#,
            "content.kind.ts.stack.gap: unknown variant `huge`",
        ),
        // A kind the host does not know.
        (
            r#"{"kind":{"x.sparkline":{}}}"#,
            "content.kind: unknown variant `x.sparkline`",
        ),
        // An icon of a kind outside the closed set.
        (
            r#"{"kind":{"ts.icon":{"icon":{"cursor":"x"}}}}"#,
            "content.kind.ts.icon.icon: unknown variant `cursor`",
        ),
    ];
    for (text, start) in cases {
        let refusal = refusal_of_content(&json(text));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{text}");
        assert!(
            refusal.detail.starts_with(start),
            "{text}: {}",
            refusal.detail
        );
    }
}

#[test]
fn a_node_the_types_refuse_below_the_root_refuses_the_whole_tree() {
    let tree = json(
        r#"{"kind":{"ts.stack":{"children":[
            {"kind":{"ts.text":{"text":"kept"}}},
            {"kind":{"x.sparkline":{}}}]}}}"#,
    );
    let refusal = refusal_of_content(&tree);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal
            .detail
            .starts_with("content.kind.ts.stack.children[1].kind: "),
        "{}",
        refusal.detail
    );
}

#[test]
fn diagnostics_are_kept_up_to_a_cap_and_counted_beyond_it() {
    let rejected = (0..200).map(|_| keyed_text("\u{200b}", "x"));
    let checked = valid_content(stack(rejected));
    assert_eq!(checked.diagnostics.len(), 16);
    assert_eq!(checked.omitted, 200 - 16);
}

// --- a tree from every builder -----------------------------------------

#[test]
fn a_tree_from_every_builder_decodes_with_no_diagnostics() {
    let content: Node<Never> = ui::vstack()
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
    let checked = valid_content(content);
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
        let checked = valid_content(ui::icon(icon.clone()));
        let ValidKind::Icon { icon: decoded, .. } = &checked.value.kind else {
            panic!("expected an icon");
        };
        assert_eq!(decoded, &Some(icon));
    }
}

// --- fuzz --------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*: enough spread for tree shapes, and a fixed seed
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

/// A random tree of `budget` nodes at most: containers, leaves of several
/// kinds, and keys that are blank, take a path's shape or collide with a
/// sibling's.
fn random_node(rng: &mut Rng, budget: &mut usize) -> Node<Never> {
    *budget = budget.saturating_sub(1);
    let key = match rng.below(8) {
        0 => Some(["a", "b", "", "\u{200b}", "#0", "a/b"][rng.below(6)]),
        _ => None,
    };
    match rng.below(6) {
        0 | 1 if *budget > 0 => {
            let mut stack = ui::vstack().when_some(key, |stack, key| stack.key(key));
            for _ in 0..rng.below(4) {
                if *budget == 0 {
                    break;
                }
                stack = stack.child(random_node(rng, budget));
            }
            stack.into()
        }
        2 => ui::text("x")
            .when_some(key, |text, key| text.key(key))
            .into(),
        3 => ui::badge("x")
            .when_some(key, |badge, key| badge.key(key))
            .into(),
        4 => ui::progress("x")
            .fraction(0.5)
            .when_some(key, |progress, key| progress.key(key))
            .into(),
        _ => ui::divider().into(),
    }
}

#[test]
fn random_trees_never_panic_and_an_accepted_one_names_each_node_apart() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut accepted_count = 0;
    for _ in 0..5_000 {
        let mut budget = 1 + rng.below(30);
        let tree = content_json(random_node(&mut rng, &mut budget));
        if let Ok(checked) = content_result(&tree) {
            accepted_count += 1;
            assert_distinct(&all_paths(&checked.value));
        }
    }
    assert!(
        accepted_count > 1_000,
        "the generator made too few valid trees: {accepted_count}"
    );
}

#[test]
fn damaged_text_never_panics() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let sample = content_json(
        ui::vstack()
            .key("root")
            .child(ui::text("Title").highlights(vec![0, 1]).max_lines(2))
            .child(ui::facts([("a", FactValue::from("b"))]))
            .child(ui::progress("x").fraction(0.5)),
    );
    let mut refused = 0;
    for _ in 0..5_000 {
        let mut bytes = sample.as_str().as_bytes().to_vec();
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(bytes.len());
            match rng.below(3) {
                0 => {
                    bytes.remove(at);
                }
                1 => bytes[at] = b"{}[]\",:0-x"[rng.below(10)],
                _ => bytes.insert(at, b"{}[]\",:0-x"[rng.below(10)]),
            }
        }
        // A cut inside a multi-byte character is not text, and a tree
        // is a `String`.
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if content_result(&json(text)).is_err() {
            refused += 1;
        }
    }
    assert!(
        refused > 1_000,
        "the damage was too mild: {refused} refused"
    );
}

#[test]
fn resolving_icons_drops_the_ones_the_resolver_refuses_and_keeps_the_nodes() {
    let content: Node<Never> = ui::vstack()
        .child(ui::icon(Icon::Emoji("keep".into())))
        .child(ui::icon(Icon::AssetIcon("../escape.png".into())))
        .into();
    let mut resolve = Icons::new(|icon| match icon {
        Icon::AssetIcon(_) => None,
        Icon::Emoji(text) => Some(text.len()),
        _ => None,
    });
    let resolved = validate_content_with(&content_json(content), &Caps::HOST, &mut resolve)
        .expect("a valid tree")
        .value;
    let kids = match &resolved.kind {
        ValidKind::Stack { children, .. } => children,
        other => panic!("expected a stack, got {other:?}"),
    };
    assert!(matches!(
        &kids[0].kind,
        ValidKind::Icon { icon: Some(4), .. }
    ));
    assert!(matches!(&kids[1].kind, ValidKind::Icon { icon: None, .. }));
}

/// Records each text it is asked about and moves its offsets by ten.
#[derive(Default)]
struct Shifting {
    seen: Vec<(String, Vec<u32>)>,
}

impl Resolve for Shifting {
    type Icon = Icon;

    fn icon(&mut self, icon: Icon) -> Option<Icon> {
        Some(icon)
    }

    fn highlights(&mut self, text: &str, offsets: Vec<u32>) -> Vec<u32> {
        self.seen.push((text.to_owned(), offsets.clone()));
        offsets.into_iter().map(|offset| offset + 10).collect()
    }
}

#[test]
fn resolving_highlights_rewrites_the_offsets_of_every_text_and_keeps_the_tree() {
    let content = || -> Node<Never> {
        ui::vstack()
            .child(ui::text("ab").highlights(vec![0, 1]))
            .child(
                ui::hstack()
                    .child(ui::badge("not a text"))
                    .child(ui::text("cde").key("deep").highlights(vec![2])),
            )
            .into()
    };
    let before = valid_content(content()).value;
    let mut resolve = Shifting::default();
    let resolved = validate_content_with(&content_json(content()), &Caps::HOST, &mut resolve)
        .expect("a valid tree")
        .value;

    assert_eq!(
        resolve.seen,
        [("ab".to_owned(), vec![0, 1]), ("cde".to_owned(), vec![2])],
        "each text once, depth first, with its own offsets"
    );
    let outer = children(&resolved);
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
    assert_eq!(crate::model::Caps::HOST.markdown_links(), 200);
}

// --- refusal texts -----------------------------------------------------
//
// The texts reach the gadget's console, so each names the cause and, where
// the tree has a place for it, the place in the gadget's own tree.

fn detail_of(node: impl Into<Node<Never>>) -> String {
    content_refusal(node).detail
}

/// The path of the node `index` levels down a `chain`: every node is the
/// first child of the one before.
fn chain_path(index: usize) -> String {
    match index {
        0 => "/".to_owned(),
        _ => format!("/{}", vec!["#0"; index].join("/")),
    }
}

#[test]
fn a_too_deep_refusal_names_where_the_nesting_goes_too_deep() {
    assert_eq!(
        detail_of(chain(25)),
        format!(
            "{}: the content nests to depth 25, the limit is 24",
            chain_path(23)
        )
    );
}

const PAST_THE_LIMIT: &str = "node number 2001 of the tree brings it past its limit, \
                              2001 nodes, the limit is 2000";

/// A root over nine containers that share 2 000 leaves in runs of at most
/// 223, so no container holds more children than the cap. The last leaf is
/// the node that crosses the limit.
fn broad(root_key: Option<&str>, last_group_key: Option<&str>) -> Node<Never> {
    let groups = (0..9).map(|group| -> Node<Never> {
        let leaves = if group == 8 { 207 } else { 223 };
        let last_key = last_group_key.filter(|_| group == 8);
        ui::vstack()
            .children((0..leaves).map(|_| text_node("x")))
            .when_some(last_key, |stack, key| stack.key(key))
            .into()
    });
    ui::vstack()
        .children(groups)
        .when_some(root_key, |stack, key| stack.key(key))
        .into()
}

#[test]
fn the_node_limit_refusal_names_the_node_that_crosses_it() {
    assert_eq!(
        detail_of(broad(None, None)),
        format!("/#8/#206: {PAST_THE_LIMIT}")
    );
}

#[test]
fn the_node_limit_refusal_names_the_path_through_keyed_containers() {
    assert_eq!(
        detail_of(broad(None, Some("results"))),
        format!("/results/#206: {PAST_THE_LIMIT}")
    );
    assert_eq!(
        detail_of(broad(Some("app"), None)),
        format!("/app/#8/#206: {PAST_THE_LIMIT}")
    );
}

#[test]
fn a_node_past_the_cut_of_its_container_is_not_named() {
    // The walk keeps 256 children of a container; a node further along
    // has no path of its own. Seven containers of at most 250 leaves come
    // first, so that the cut container holds the node that crosses the
    // limit.
    let tree = |last: usize, seventh: usize| {
        let mut containers: Vec<Node<Never>> = (0..6)
            .map(|_| stack((0..250).map(|_| text_node("x"))))
            .collect();
        containers.push(stack((0..seventh).map(|_| text_node("x"))));
        containers.push(stack((0..last).map(|_| text_node("x"))));
        stack(containers)
    };
    assert_eq!(
        detail_of(tree(256, 236)),
        format!("/#7/#255: {PAST_THE_LIMIT}"),
        "the 256th child is the last one the walk keeps"
    );
    assert_eq!(
        detail_of(tree(257, 235)),
        "2001 nodes, the limit is 2000",
        "the 257th is cut and replaced by a more row"
    );
}

#[test]
fn a_long_path_is_cut_to_a_fixed_size() {
    // 20 levels of the longest raw keys, each 1 536 bytes once `%` is
    // escaped, with the last leaf crossing the limit: the path is cut at
    // its start and keeps its end.
    let key = "%".repeat(512);
    let spine = 20usize;
    let leaves_per_level = 99usize;
    let mut level: Option<Node<Never>> = None;
    for depth in (0..spine).rev() {
        let leaves = if depth + 1 == spine {
            2001 - spine - (spine - 1) * leaves_per_level
        } else {
            leaves_per_level
        };
        let mut children: Vec<Node<Never>> = (0..leaves).map(|_| text_node("x")).collect();
        children.extend(level.take());
        level = Some(ui::vstack().key(key.as_str()).children(children).into());
    }
    let detail = detail_of(level.expect("a spine"));
    assert!(detail.len() < 1024, "{} bytes", detail.len());
    assert!(detail.starts_with('\u{2026}'), "{detail}");
    assert!(detail.contains("%25%25"), "{detail}");
    assert!(
        detail.ends_with(&format!("\u{2026}: {PAST_THE_LIMIT}"))
            || detail.ends_with(PAST_THE_LIMIT),
        "{detail}"
    );
}
