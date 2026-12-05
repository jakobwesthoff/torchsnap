// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the placement rules for an inline view and a results list,
//! the rows' encoding and the height check.

use crate::model;
use crate::model::{
    Caps, Checked, DiagnosticKind, RefusalKind, ValidInline, ValidKind, ValidResults,
};
use crate::{ValidateContent as _, ValidateInline as _};
use torchsnap_gadget_ui::ui::{self, FactValue};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Action, Actions, Icon, Never, Prop, Slot, Value};

fn p(name: &str, value: Value) -> Prop {
    Prop::new(name, value)
}

fn t(name: &str, value: &str) -> Prop {
    Prop::new(name, Value::Text(value.into()))
}

fn node(kind: &str, key: Option<&str>, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.into(),
        key: key.map(str::to_owned),
        props,
        children,
    }
}

fn tree(nodes: Vec<WireNode>) -> WireTree {
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

fn text_node(content: &str) -> WireNode {
    node("ts.text", None, vec![t("text", content)], vec![])
}

/// An inline root with `props` over the given content nodes.
fn inline_wire(props: Vec<Prop>, content: Vec<WireNode>) -> WireTree {
    let children = if content.is_empty() { vec![] } else { vec![1] };
    let mut nodes = vec![node("ts.inline", Some("answer"), props, children)];
    nodes.extend(content);
    tree(nodes)
}

fn good_props() -> Vec<Prop> {
    vec![t("title", "4"), p("score", Value::Int(900))]
}

fn inline_of(wire: &WireTree) -> Result<Checked<ValidInline<Icon>>, model::Refusal> {
    model::validate_inline(wire, &Caps::HOST)
}

fn inline_refusal(wire: &WireTree) -> RefusalKind {
    match inline_of(wire) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal.kind,
    }
}

fn inline_ok(wire: &WireTree) -> Checked<ValidInline<Icon>> {
    inline_of(wire).unwrap_or_else(|refusal| panic!("expected a valid inline, got {refusal}"))
}

fn kinds<T>(checked: &Checked<T>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

// --- inline ------------------------------------------------------------

#[test]
fn a_calculator_style_inline_decodes_whole() {
    let wire = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", "copy")
        .copy("copy")
        .scored(1000)
        .encode_with(|message| Ok((*message).to_owned()))
        .expect("encodes");
    let checked = inline_ok(&wire);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let inline = checked.value;
    assert_eq!(inline.key, "answer".replace("answer", "result"));
    assert_eq!(inline.title, "4");
    assert_eq!(inline.score, 1000);
    let expected = Actions::new()
        .primary("Copy to Clipboard", "copy".to_owned())
        .copy("copy".to_owned());
    assert_eq!(inline.actions, expected);
    assert!(matches!(inline.content.kind, ValidKind::Stack { .. }));
    assert_eq!(inline.content.path, "/");
}

#[test]
fn a_valid_inline_reads_through_its_accessors_and_parts() {
    let wire = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", "copy")
        .scored(700)
        .encode_with(|message| Ok((*message).to_owned()))
        .expect("encodes");
    let inline = inline_ok(&wire).value;
    let actions = Actions::new().primary("Copy to Clipboard", "copy".to_owned());

    assert_eq!(
        (inline.key(), inline.title(), inline.score()),
        ("result", "4", 700)
    );
    assert_eq!(inline.actions(), &actions);
    assert_eq!(inline.content().path(), "/");
    let content = inline.content().clone();

    let parts = inline.into_parts();
    assert_eq!(
        (parts.key.as_str(), parts.title.as_str(), parts.score),
        ("result", "4", 700)
    );
    assert_eq!(parts.actions, actions);
    assert_eq!(parts.content, content);
}

#[test]
fn the_root_of_an_inline_must_be_an_inline() {
    let mut wire = inline_wire(good_props(), vec![text_node("x")]);
    wire.nodes[0].kind = "ts.stack".into();
    assert_eq!(inline_refusal(&wire), RefusalKind::WrongRoot);
}

#[test]
fn a_blank_title_refuses_the_inline() {
    for title in ["", "   ", "\u{200b}\u{202e}", "\n"] {
        let wire = inline_wire(vec![t("title", title)], vec![text_node("x")]);
        assert_eq!(
            inline_refusal(&wire),
            RefusalKind::BlankTitle,
            "title {title:?}"
        );
    }
    let missing = inline_wire(vec![], vec![text_node("x")]);
    assert_eq!(inline_refusal(&missing), RefusalKind::BlankTitle);
}

#[test]
fn the_title_is_cleaned_and_cut_like_a_line() {
    let wire = inline_wire(
        vec![t("title", &format!("a\u{7}b{}", "c".repeat(300)))],
        vec![text_node("x")],
    );
    let checked = inline_ok(&wire);
    assert!(checked.value.title.starts_with("ab"));
    assert_eq!(checked.value.title.chars().count(), 256);
    assert_eq!(kinds(&checked), [DiagnosticKind::TextCut]);
}

#[test]
fn an_inline_needs_a_usable_key() {
    for key in [None, Some(""), Some("\u{200b}"), Some(&*"k".repeat(129))] {
        let mut wire = inline_wire(good_props(), vec![text_node("x")]);
        wire.nodes[0].key = key.map(str::to_owned);
        assert_eq!(
            inline_refusal(&wire),
            RefusalKind::MissingKey,
            "key {key:?}"
        );
    }
}

#[test]
fn the_score_is_clamped_to_0_through_1000_and_defaults_to_zero() {
    for (given, expected) in [
        (1500, 1000),
        (1000, 1000),
        (0, 0),
        (-5, 0),
        (i64::MAX, 1000),
    ] {
        let wire = inline_wire(
            vec![t("title", "x"), p("score", Value::Int(given))],
            vec![text_node("x")],
        );
        assert_eq!(inline_ok(&wire).value.score, expected, "given {given}");
    }
    let wire = inline_wire(vec![t("title", "x")], vec![text_node("x")]);
    assert_eq!(inline_ok(&wire).value.score, 0);
}

#[test]
fn an_inline_holds_exactly_one_content_node() {
    let none = inline_wire(good_props(), vec![]);
    assert_eq!(inline_refusal(&none), RefusalKind::InlineContent);
    let mut two = inline_wire(good_props(), vec![text_node("a"), text_node("b")]);
    two.nodes[0].children = vec![1, 2];
    assert_eq!(inline_refusal(&two), RefusalKind::InlineContent);
}

/// `props` plus a `requires-ui` above the host's level.
fn newer(mut props: Vec<Prop>) -> Vec<Prop> {
    props.push(p("requires-ui", Value::Int(2)));
    props
}

fn falling_back_to(mut props: Vec<Prop>, index: u32) -> Vec<Prop> {
    props.push(p("fallback", Value::Nodes(vec![index])));
    props
}

fn text_of(node: &model::ValidNode<Icon>) -> &str {
    match &node.kind {
        ValidKind::Text { content, .. } => content,
        other => panic!("expected a text, got {other:?}"),
    }
}

#[test]
fn an_inline_root_that_needs_a_newer_ui_level_is_refused() {
    let wire = inline_wire(newer(good_props()), vec![text_node("x")]);
    assert_eq!(inline_refusal(&wire), RefusalKind::RootUnusable);

    let mut same = good_props();
    same.push(p("requires-ui", Value::Int(1)));
    let checked = inline_ok(&inline_wire(same, vec![text_node("x")]));
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn an_inline_root_that_needs_a_newer_ui_level_takes_its_fallback() {
    let wire = tree(vec![
        node(
            "ts.inline",
            Some("newer"),
            falling_back_to(newer(vec![t("title", "Newer")]), 2),
            vec![1],
        ),
        text_node("drawn by a newer host"),
        node(
            "ts.inline",
            Some("older"),
            vec![t("title", "Older"), t("action.copy.command", "copy")],
            vec![3],
        ),
        text_node("drawn here"),
    ]);
    let checked = inline_ok(&wire);
    assert_eq!(kinds(&checked), [DiagnosticKind::UnusableKind]);
    let inline = checked.value;
    assert_eq!(
        (inline.key.as_str(), inline.title.as_str()),
        ("older", "Older")
    );
    assert_eq!(inline.actions, Actions::new().copy("copy".to_owned()));
    assert_eq!(text_of(&inline.content), "drawn here");
}

#[test]
fn an_inline_fallback_that_is_not_an_inline_refuses_the_view() {
    let wire = tree(vec![
        node(
            "ts.inline",
            Some("newer"),
            falling_back_to(newer(good_props()), 2),
            vec![1],
        ),
        text_node("drawn by a newer host"),
        text_node("not an inline"),
    ]);
    assert_eq!(inline_refusal(&wire), RefusalKind::WrongRoot);
}

/// An inline root that falls back `hops` times through inlines of a newer
/// level before one this host draws.
fn inline_fallback_chain(hops: usize) -> WireTree {
    let mut nodes: Vec<WireNode> = (0..hops)
        .map(|hop| {
            node(
                "ts.inline",
                Some(&format!("newer-{hop}")),
                falling_back_to(newer(good_props()), hop as u32 + 1),
                vec![],
            )
        })
        .collect();
    nodes.push(node(
        "ts.inline",
        Some("answer"),
        good_props(),
        vec![hops as u32 + 1],
    ));
    nodes.push(text_node("x"));
    tree(nodes)
}

#[test]
fn an_inline_fallback_chain_counts_like_nesting_against_the_depth_cap() {
    // The root stands above the content, so 23 hops put the content at
    // depth 24, as deep as nesting may go.
    assert_eq!(inline_ok(&inline_fallback_chain(23)).value.key, "answer");
    assert_eq!(
        inline_refusal(&inline_fallback_chain(24)),
        RefusalKind::TooDeep,
        "one hop more crosses the cap"
    );
}

#[test]
fn an_inline_fallback_chain_past_the_depth_cap_is_refused_on_a_small_stack() {
    let wire = inline_fallback_chain(1_998);
    assert_eq!(wire.nodes.len(), 2_000, "the chain fills the node cap");
    let refused = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || inline_of(&wire).map(|_| ()).map_err(|refusal| refusal.kind))
        .expect("the thread starts")
        .join()
        .expect("the validator returns instead of overflowing its stack");
    assert_eq!(refused, Err(RefusalKind::TooDeep));
}

#[test]
fn kinds_that_arrive_with_a_later_step_refuse_the_inline() {
    for kind in ["ts.scroll", "ts.group"] {
        let wire = inline_wire(good_props(), vec![node(kind, None, vec![], vec![])]);
        assert_eq!(inline_refusal(&wire), RefusalKind::LaterStep, "{kind}");
    }
}

#[test]
fn kinds_that_do_not_belong_in_an_inline_refuse_it() {
    for kind in [
        "ts.collection",
        "ts.detail",
        "ts.form",
        "ts.item",
        "ts.results",
        "ts.inline",
    ] {
        let wire = inline_wire(good_props(), vec![node(kind, None, vec![], vec![])]);
        assert_eq!(inline_refusal(&wire), RefusalKind::MisplacedKind, "{kind}");
    }
    let nested = inline_wire(
        good_props(),
        vec![
            node("ts.stack", None, vec![], vec![2]),
            node("ts.collection", None, vec![], vec![]),
        ],
    );
    assert_eq!(inline_refusal(&nested), RefusalKind::MisplacedKind);
}

#[test]
fn an_action_property_below_the_root_refuses_the_inline() {
    let mut content = text_node("x");
    content.props.push(t("action.primary.command", "run"));
    let wire = inline_wire(good_props(), vec![content]);
    assert_eq!(inline_refusal(&wire), RefusalKind::ActionInContent);
}

#[test]
fn an_action_command_over_4_kib_refuses_the_inline() {
    let mut props = good_props();
    props.push(t("action.primary.command", &"c".repeat(4097)));
    assert_eq!(
        inline_refusal(&inline_wire(props, vec![text_node("x")])),
        RefusalKind::ActionTooLarge
    );
    let mut props = good_props();
    props.push(t("action.primary.command", &"c".repeat(4096)));
    inline_ok(&inline_wire(props, vec![text_node("x")]));
}

#[test]
fn a_slot_is_filled_by_its_command_and_a_label_alone_is_ignored() {
    let mut props = good_props();
    props.push(t("action.secondary.label", "Open"));
    props.push(t("action.copy.command", "copy"));
    props.push(t("action.reveal.label", "Show"));
    props.push(t("action.reveal.command", "reveal"));
    let checked = inline_ok(&inline_wire(props, vec![text_node("x")]));
    let actions = &checked.value.actions;
    assert_eq!(actions.secondary, None);
    assert_eq!(actions.copy, Some(Action::new("copy".to_owned())));
    assert_eq!(
        actions.reveal,
        Some(Action::labeled("Show", "reveal".to_owned()))
    );
    assert_eq!(kinds(&checked), [DiagnosticKind::MissingProperty]);
}

#[test]
fn every_slot_name_is_read() {
    let mut props = good_props();
    for slot in [
        "primary",
        "secondary",
        "copy",
        "reveal",
        "delete",
        "open-settings",
    ] {
        props.push(t(&format!("action.{slot}.command"), slot));
    }
    let actions = inline_ok(&inline_wire(props, vec![text_node("x")]))
        .value
        .actions;
    let filled: Vec<Slot> = actions.iter().map(|(slot, _)| slot).collect();
    assert_eq!(
        filled,
        [
            Slot::Primary,
            Slot::Secondary,
            Slot::Copy,
            Slot::Reveal,
            Slot::Delete,
            Slot::OpenSettings
        ]
    );
}

#[test]
fn an_inline_text_is_block_text_and_is_not_cut_to_a_line() {
    let wire = inline_wire(good_props(), vec![text_node(&"a".repeat(5000))]);
    let checked = inline_ok(&wire);
    let ValidKind::Text { content, .. } = &checked.value.content.kind else {
        panic!("expected a text");
    };
    assert_eq!(content.chars().count(), 5000);
}

#[test]
fn content_that_the_layout_estimate_puts_over_140_points_gets_a_warning() {
    let tall: model::Content = ui::vstack()
        .children((0..8).map(|n| ui::text(format!("line {n}"))))
        .into();
    let wire = ui::inline::<Never>("k", "t", tall)
        .scored(1)
        .encode_with(|_| unreachable!("no actions"))
        .expect("encodes");
    let checked = inline_ok(&wire);
    assert_eq!(kinds(&checked), [DiagnosticKind::TallerThanFrame]);

    let short = ui::inline::<Never>("k", "t", ui::content::value("4", "2+2"))
        .scored(1)
        .encode_with(|_| unreachable!("no actions"))
        .expect("encodes");
    assert!(inline_ok(&short).diagnostics.is_empty());
}

#[test]
fn the_inline_helpers_for_authors_encode_and_validate_in_one_call() {
    let inline = ui::inline("k", "4", ui::content::value("4", "2+2"))
        .primary("Copy", 7u8)
        .scored(500);
    let checked = inline
        .validate_with(|message| Ok(format!("m{message}")))
        .expect("valid");
    assert_eq!(checked.value.score, 500);
    assert_eq!(
        checked.value.actions.primary,
        Some(Action::labeled("Copy", "m7".to_owned()))
    );
    let refused = ui::inline("k", "  ", ui::text("x"))
        .scored(1)
        .validate_with(|_: &u8| Ok(String::new()))
        .expect_err("a blank title");
    assert_eq!(refused.kind, RefusalKind::BlankTitle);
}

#[test]
fn map_icons_reaches_the_icons_inside_an_inline() {
    let inline = ui::inline::<Never>(
        "k",
        "t",
        ui::vstack().child(ui::icon(Icon::Emoji("x".into()))),
    )
    .scored(1)
    .validate_with(|_| unreachable!("no actions"))
    .expect("valid")
    .value;
    let mapped = inline.map_icons(&mut |icon| match icon {
        Icon::Emoji(text) => Some(text.len()),
        _ => None,
    });
    let ValidKind::Stack { children, .. } = &mapped.content.kind else {
        panic!("expected a stack");
    };
    assert!(matches!(
        &children[0].kind,
        ValidKind::Icon { icon: Some(1), .. }
    ));
}

// --- fit ---------------------------------------------------------------

#[test]
fn fit_reports_what_the_room_cuts_and_what_the_minimum_pads() {
    let tall: model::Content = ui::vstack()
        .gap(ui::Gap::None)
        .children((0..7).map(|n| ui::text(format!("line {n}"))))
        .into();
    // 7 body lines of 20 points plus 24 points of frame padding.
    let fit = ui::fit(&tall, ui::layout::INLINE_MAX_HEIGHT);
    assert_eq!(fit.natural, 164.0);
    assert_eq!(fit.frame, 140.0);
    assert_eq!(fit.cut, 24.0);
    assert_eq!(fit.padded, 0.0);

    let roomy = ui::fit(&tall, 200.0);
    assert_eq!(roomy.frame, 164.0);
    assert_eq!(roomy.cut, 0.0);

    let short: model::Content = ui::text("x").caption().into();
    let fit = ui::fit(&short, 140.0);
    assert_eq!(fit.natural, 40.0);
    assert_eq!(fit.frame, 56.0);
    assert_eq!(fit.padded, 16.0);
    assert_eq!(fit.cut, 0.0);
}

// --- results -----------------------------------------------------------

fn rows_wire(rows: Vec<WireNode>) -> WireTree {
    let children: Vec<u32> = (1..=rows.len() as u32).collect();
    let mut nodes = vec![node("ts.results", None, vec![], children)];
    nodes.extend(rows);
    tree(nodes)
}

fn item_node(key: &str, title: &str) -> WireNode {
    node("ts.item", Some(key), vec![t("title", title)], vec![])
}

fn results_of(wire: &WireTree) -> Result<Checked<ValidResults<Icon>>, model::Refusal> {
    model::validate_results(wire, &Caps::HOST)
}

fn results_ok(wire: &WireTree) -> Checked<ValidResults<Icon>> {
    results_of(wire).unwrap_or_else(|refusal| panic!("expected valid results, got {refusal}"))
}

#[test]
fn rows_survive_encoding_and_validation_field_for_field() {
    let rows = vec![
        ui::item("b", "Beta")
            .subtitle("Second")
            .icon(Icon::HeroIcon("heroicons:bolt".into()))
            .keywords(["x", "y"])
            .title_highlights(vec![0, 2])
            .subtitle_highlights(vec![1])
            .primary("Open", 1u8)
            .copy(Action::labeled("Copy it", 2u8))
            .scored(900),
        ui::item("a", "Alpha").scored(0),
    ];
    let encoded = model::encode_results(&rows, |message| Ok(message.to_string()));
    assert!(encoded.dropped.is_empty());
    let checked = results_ok(&encoded.tree);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let items = checked.value.items;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].key, "b");
    assert_eq!(items[0].title, "Beta");
    assert_eq!(items[0].subtitle.as_deref(), Some("Second"));
    assert_eq!(items[0].icon, Some(Icon::HeroIcon("heroicons:bolt".into())));
    assert_eq!(items[0].keywords, ["x", "y"]);
    assert_eq!(items[0].title_highlights, [0, 2]);
    assert_eq!(items[0].subtitle_highlights, [1]);
    assert_eq!(items[0].score, 900);
    assert_eq!(
        items[0].actions.primary,
        Some(Action::labeled("Open", "1".to_owned()))
    );
    assert_eq!(
        items[0].actions.copy,
        Some(Action::labeled("Copy it", "2".to_owned()))
    );
    assert_eq!(items[1].key, "a");
    assert_eq!(items[1].score, 0);
    assert_eq!(items[1].actions, Actions::new());
}

#[test]
fn valid_rows_read_through_their_accessors_and_parts() {
    let rows = vec![
        ui::item("b", "Beta")
            .subtitle("Second")
            .icon(Icon::HeroIcon("heroicons:bolt".into()))
            .keywords(["x", "y"])
            .title_highlights(vec![0, 2])
            .subtitle_highlights(vec![1])
            .primary("Open", 1u8)
            .scored(900),
        ui::item("a", "Alpha").scored(0),
    ];
    let encoded = model::encode_results(&rows, |message| Ok(message.to_string()));
    let results = results_ok(&encoded.tree).value;
    let primary = Actions::new().primary("Open", "1".to_owned());

    let [full, bare] = results.items() else {
        panic!("expected two rows, got {results:?}");
    };
    assert_eq!(
        (full.key(), full.title(), full.subtitle(), full.score()),
        ("b", "Beta", Some("Second"), 900)
    );
    assert_eq!(full.icon(), Some(&Icon::HeroIcon("heroicons:bolt".into())));
    assert_eq!(full.keywords(), ["x", "y"]);
    assert_eq!(full.title_highlights(), [0, 2]);
    assert_eq!(full.subtitle_highlights(), [1]);
    assert_eq!(full.actions(), &primary);
    assert_eq!(
        (bare.key(), bare.subtitle(), bare.icon(), bare.score()),
        ("a", None, None, 0)
    );
    assert!(bare.keywords().is_empty() && bare.title_highlights().is_empty());
    assert_eq!(bare.actions(), &Actions::new());

    let read = results.items().to_vec();
    let items = results.into_items();
    assert_eq!(items, read, "into_items hands out the rows items() reads");
    let parts = items.into_iter().next().expect("two rows").into_parts();
    assert_eq!(
        (parts.key.as_str(), parts.title.as_str(), parts.score),
        ("b", "Beta", 900)
    );
    assert_eq!(parts.subtitle.as_deref(), Some("Second"));
    assert_eq!(parts.icon, Some(Icon::HeroIcon("heroicons:bolt".into())));
    assert_eq!(parts.keywords, ["x", "y"]);
    assert_eq!(parts.title_highlights, [0, 2]);
    assert_eq!(parts.subtitle_highlights, [1]);
    assert_eq!(parts.actions, primary);
}

#[test]
fn an_empty_results_tree_is_valid_and_empty() {
    let encoded = model::encode_results::<u8>(&[], |_| unreachable!("no rows"));
    assert_eq!(encoded.tree.nodes.len(), 1);
    assert!(results_ok(&encoded.tree).value.items.is_empty());
}

#[test]
fn a_row_whose_message_does_not_encode_is_dropped_and_named() {
    let rows = vec![
        ui::item("good", "Good").primary("Go", 1u8).scored(1),
        ui::item("bad", "Bad").primary("Go", 2u8).scored(1),
        ui::item("after", "After").scored(1),
    ];
    let encoded = model::encode_results(&rows, |message| {
        if *message == 2 {
            Err("too large".into())
        } else {
            Ok(message.to_string())
        }
    });
    assert_eq!(encoded.dropped.len(), 1);
    assert_eq!(encoded.dropped[0].key, "bad");
    assert_eq!(encoded.dropped[0].error.slot, Slot::Primary);
    let keys: Vec<String> = results_ok(&encoded.tree)
        .value
        .items
        .into_iter()
        .map(|item| item.key)
        .collect();
    assert_eq!(keys, ["good", "after"]);
}

#[test]
fn the_root_of_results_must_be_results() {
    let mut wire = rows_wire(vec![item_node("a", "A")]);
    wire.nodes[0].kind = "ts.stack".into();
    let refusal = results_of(&wire).expect_err("wrong root");
    assert_eq!(refusal.kind, RefusalKind::WrongRoot);
}

#[test]
fn a_child_that_is_not_an_item_is_dropped() {
    let wire = rows_wire(vec![text_node("stray"), item_node("a", "A")]);
    let checked = results_ok(&wire);
    assert_eq!(checked.value.items.len(), 1);
    assert_eq!(kinds(&checked), [DiagnosticKind::MisplacedKind]);
}

#[test]
fn an_item_without_a_usable_title_or_key_is_dropped() {
    let wire = rows_wire(vec![
        item_node("blank", "\u{200b}"),
        node("ts.item", Some("none"), vec![], vec![]),
        node("ts.item", None, vec![t("title", "No key")], vec![]),
        item_node(&"k".repeat(129), "Long key"),
        item_node("kept", "Kept"),
    ]);
    let checked = results_ok(&wire);
    let keys: Vec<&str> = checked.value.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["kept"]);
    assert_eq!(checked.diagnostics.len(), 4);
}

#[test]
fn a_duplicate_item_key_drops_the_later_item() {
    let wire = rows_wire(vec![
        item_node("a", "First"),
        item_node("a", "Second"),
        item_node("b", "Third"),
    ]);
    let checked = results_ok(&wire);
    let titles: Vec<&str> = checked
        .value
        .items
        .iter()
        .map(|i| i.title.as_str())
        .collect();
    assert_eq!(titles, ["First", "Third"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::DuplicateKey]);
}

fn titles_of(checked: &Checked<ValidResults<Icon>>) -> Vec<&str> {
    checked
        .value
        .items
        .iter()
        .map(|item| item.title.as_str())
        .collect()
}

#[test]
fn a_row_that_needs_a_newer_ui_level_is_dropped() {
    let wire = rows_wire(vec![
        node("ts.item", Some("a"), newer(vec![t("title", "A")]), vec![]),
        item_node("b", "B"),
    ]);
    let checked = results_ok(&wire);
    assert_eq!(titles_of(&checked), ["B"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::UnusableKind]);

    let same = vec![t("title", "A"), p("requires-ui", Value::Int(1))];
    let checked = results_ok(&rows_wire(vec![node("ts.item", Some("a"), same, vec![])]));
    assert_eq!(titles_of(&checked), ["A"]);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn a_row_that_needs_a_newer_ui_level_takes_its_fallback() {
    // The fallback reuses the unusable row's key: it stands where that
    // row stood, so the key is not a duplicate.
    let wire = tree(vec![
        node("ts.results", None, vec![], vec![1, 3]),
        node(
            "ts.item",
            Some("a"),
            falling_back_to(newer(vec![t("title", "Newer A")]), 2),
            vec![],
        ),
        item_node("a", "Older A"),
        item_node("b", "B"),
    ]);
    let checked = results_ok(&wire);
    assert_eq!(titles_of(&checked), ["Older A", "B"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::UnusableKind]);
}

#[test]
fn a_row_fallback_that_is_not_an_item_is_dropped() {
    let wire = tree(vec![
        node("ts.results", None, vec![], vec![1, 3]),
        node(
            "ts.item",
            Some("a"),
            falling_back_to(newer(vec![t("title", "A")]), 2),
            vec![],
        ),
        text_node("not a row"),
        item_node("b", "B"),
    ]);
    let checked = results_ok(&wire);
    assert_eq!(titles_of(&checked), ["B"]);
    assert_eq!(
        kinds(&checked),
        [DiagnosticKind::UnusableKind, DiagnosticKind::MisplacedKind]
    );
}

#[test]
fn a_required_row_that_needs_a_newer_ui_level_refuses_the_results() {
    let mut props = newer(vec![t("title", "A")]);
    props.push(p("required", Value::Flag(true)));
    let wire = rows_wire(vec![
        node("ts.item", Some("a"), props, vec![]),
        item_node("b", "B"),
    ]);
    let refusal = results_of(&wire).expect_err("a required row is unusable");
    assert_eq!(refusal.kind, RefusalKind::RequiredNodeUnusable);
}

/// One row that falls back `hops` times through rows of a newer level
/// before one this host draws.
fn row_fallback_chain(hops: usize) -> WireTree {
    let mut nodes = vec![node("ts.results", None, vec![], vec![1])];
    nodes.extend((0..hops).map(|hop| {
        node(
            "ts.item",
            Some(&format!("newer-{hop}")),
            falling_back_to(newer(vec![t("title", "Newer")]), hop as u32 + 2),
            vec![],
        )
    }));
    nodes.push(item_node("kept", "Kept"));
    tree(nodes)
}

#[test]
fn a_row_fallback_chain_counts_like_nesting_against_the_depth_cap() {
    // A row stands one level below the results root, so 23 hops put the
    // last row at depth 24, as deep as nesting may go.
    assert_eq!(titles_of(&results_ok(&row_fallback_chain(23))), ["Kept"]);
    let refusal = results_of(&row_fallback_chain(24)).expect_err("one hop more crosses the cap");
    assert_eq!(refusal.kind, RefusalKind::TooDeep);
}

#[test]
fn a_row_fallback_chain_past_the_depth_cap_is_refused_on_a_small_stack() {
    let wire = row_fallback_chain(1_998);
    assert_eq!(wire.nodes.len(), 2_000, "the chain fills the node cap");
    let refused = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            results_of(&wire)
                .map(|_| ())
                .map_err(|refusal| refusal.kind)
        })
        .expect("the thread starts")
        .join()
        .expect("the validator returns instead of overflowing its stack");
    assert_eq!(refused, Err(RefusalKind::TooDeep));
}

#[test]
fn items_over_512_are_cut() {
    let rows: Vec<WireNode> = (0..513).map(|n| item_node(&format!("k{n}"), "T")).collect();
    let checked = results_ok(&rows_wire(rows));
    assert_eq!(checked.value.items.len(), 512);
    assert_eq!(kinds(&checked), [DiagnosticKind::ChildrenCut]);
    let rows: Vec<WireNode> = (0..512).map(|n| item_node(&format!("k{n}"), "T")).collect();
    assert!(results_ok(&rows_wire(rows)).diagnostics.is_empty());
}

#[test]
fn an_item_score_is_a_u32_that_defaults_to_zero() {
    for (given, expected) in [(5, 5), (-1, 0), (i64::MAX, u32::MAX)] {
        let mut item = item_node("a", "A");
        item.props.push(p("score", Value::Int(given)));
        assert_eq!(
            results_ok(&rows_wire(vec![item])).value.items[0].score,
            expected
        );
    }
    assert_eq!(
        results_ok(&rows_wire(vec![item_node("a", "A")]))
            .value
            .items[0]
            .score,
        0
    );
}

#[test]
fn an_item_command_over_4_kib_drops_that_item_only() {
    let mut big = item_node("big", "Big");
    big.props
        .push(t("action.primary.command", &"c".repeat(4097)));
    let mut fine = item_node("fine", "Fine");
    fine.props
        .push(t("action.primary.command", &"c".repeat(4096)));
    let checked = results_ok(&rows_wire(vec![big, fine]));
    let keys: Vec<&str> = checked.value.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["fine"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::ActionTooLarge]);
}

#[test]
fn item_highlights_outside_their_text_are_dropped() {
    let mut item = item_node("a", "abc");
    item.props.push(t("subtitle", "xy"));
    item.props
        .push(p("title-highlights", Value::Ints(vec![0, 3, 9])));
    item.props
        .push(p("subtitle-highlights", Value::Ints(vec![1, 2])));
    let checked = results_ok(&rows_wire(vec![item]));
    assert_eq!(checked.value.items[0].title_highlights, [0]);
    assert_eq!(checked.value.items[0].subtitle_highlights, [1]);
    assert_eq!(
        kinds(&checked),
        [
            DiagnosticKind::HighlightsDropped,
            DiagnosticKind::HighlightsDropped
        ]
    );
}

#[test]
fn an_icon_kind_without_its_value_is_reported_and_the_item_stays() {
    let mut item = item_node("a", "A");
    item.props.push(t("icon-kind", "emoji"));
    let checked = results_ok(&rows_wire(vec![item]));
    assert_eq!(checked.value.items[0].icon, None);
    assert_eq!(kinds(&checked), [DiagnosticKind::MissingProperty]);
}

#[test]
fn accessories_on_a_result_row_are_ignored_with_a_diagnostic() {
    let rows = [ui::item::<u8>("a", "A")
        .accessory(ui::Accessory::text("x"))
        .scored(1)];
    let encoded = model::encode_results(&rows, |_| unreachable!("no actions"));
    let checked = results_ok(&encoded.tree);
    assert_eq!(checked.value.items().len(), 1);
    assert_eq!(kinds(&checked), [DiagnosticKind::ViewOnly]);
}

#[test]
fn a_destructive_flag_on_a_result_row_reaches_the_launcher() {
    let rows = [ui::item("a", "A")
        .delete(Action::new("remove").destructive())
        .scored(1)];
    let encoded = model::encode_results(&rows, |message: &&str| Ok(message.to_string()));
    let checked = results_ok(&encoded.tree);
    let delete = checked.value.items()[0]
        .actions()
        .delete
        .as_ref()
        .expect("the action stays");
    assert_eq!(delete.command, "remove");
    assert!(delete.destructive);
    assert!(kinds(&checked).is_empty());
}

#[test]
fn accessories_beside_a_destructive_flag_on_a_result_row_still_report() {
    let rows = [ui::item("a", "A")
        .accessory(ui::Accessory::text("x"))
        .delete(Action::new("remove").destructive())
        .scored(1)];
    let encoded = model::encode_results(&rows, |message: &&str| Ok(message.to_string()));
    let checked = results_ok(&encoded.tree);
    assert_eq!(kinds(&checked), [DiagnosticKind::ViewOnly]);
    assert!(
        checked.diagnostics[0]
            .detail
            .starts_with("accessories and cells take effect only in a view"),
        "{:?}",
        checked.diagnostics[0].detail
    );
}

#[test]
fn a_destructive_flag_on_a_search_inline_is_ignored_with_a_diagnostic() {
    let wire = ui::inline("result", "4", ui::text("4"))
        .copy(Action::new("copy").destructive())
        .scored(900)
        .encode_with(|message: &&str| Ok(message.to_string()))
        .expect("encodes");
    let checked = inline_ok(&wire);
    let copy = checked
        .value
        .actions()
        .copy
        .as_ref()
        .expect("the action stays");
    assert!(!copy.destructive);
    assert_eq!(kinds(&checked), [DiagnosticKind::ViewOnly]);
}

#[test]
fn wire_rules_hold_for_results_too() {
    let mut wire = rows_wire(vec![item_node("a", "A")]);
    wire.nodes[0].children = vec![1, 1];
    assert_eq!(
        results_of(&wire).expect_err("shared").kind,
        RefusalKind::SharedReference
    );
}

#[test]
fn map_icons_reaches_the_rows_icons() {
    let rows = vec![
        ui::item::<u8>("a", "A")
            .icon(Icon::Emoji("x".into()))
            .scored(1),
    ];
    let encoded = model::encode_results(&rows, |_| unreachable!("no actions"));
    let results = results_ok(&encoded.tree).value;
    let mapped = results.map_icons(&mut |_| None::<u8>);
    assert_eq!(mapped.items[0].icon, None);
}

#[test]
fn a_fact_value_is_text_or_time_in_an_inline_too() {
    let content: model::Content = ui::facts([("When", FactValue::from(ui::time(5)))]).into();
    let wire = ui::inline::<Never>("k", "t", content)
        .scored(1)
        .encode_with(|_| unreachable!("no actions"))
        .expect("encodes");
    let checked = inline_ok(&wire);
    assert!(checked.diagnostics.is_empty());
    let ValidKind::Facts { facts } = &checked.value.content.kind else {
        panic!("expected facts");
    };
    assert_eq!(
        facts[0].1,
        FactValue::Time {
            unix_seconds: 5,
            style: ui::TimeStyle::Relative
        }
    );
}

#[test]
fn the_estimate_agrees_before_and_after_validation() {
    let content: model::Content = ui::vstack()
        .gap(ui::Gap::Large)
        .child(ui::text("a").display().max_lines(2))
        .child(
            ui::hstack()
                .child(ui::badge("b"))
                .child(ui::icon(Icon::Emoji("x".into())).small()),
        )
        .child(ui::facts([
            ("a", FactValue::from("b")),
            ("c", FactValue::from("d")),
        ]))
        .child(ui::progress("p"))
        .child(ui::divider())
        .child(ui::spacer())
        .child(ui::time(5))
        .into();
    let before = ui::layout::estimate_height(&content, &ui::layout::HOST);
    let decoded = content.validate().expect("valid").value;
    let after = crate::estimate_valid_height(&decoded, &ui::layout::HOST);
    assert_eq!(before, after);
}
