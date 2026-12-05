// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the placement rules for an inline view and a results list,
//! the rows' encoding and the height check.

use crate::model;
use crate::model::{
    Caps, Checked, DiagnosticKind, Icons, RefusalKind, ValidKind, validate_inline_with,
    validate_results_with,
};
use crate::test_support::{
    inline_json, inline_refusal, json, refusal_of_inline, refusal_of_results, results_json,
    valid_inline, valid_results,
};
use crate::{ValidateContent as _, ValidateInline as _};
use torchsnap_gadget_ui::Never;
use torchsnap_gadget_ui::ui::{self, FactValue};
use torchsnap_ui_kit::{Action, Actions, Icon, Slot};

type Msg = &'static str;

fn kinds<T>(checked: &Checked<T>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

/// The text of an inline view with `content`, keyed `answer` and titled `4`.
fn answer(content: impl Into<model::Content>) -> ui::Inline<Msg> {
    ui::inline("answer", "4", content)
}

fn text_content(content: &str) -> model::Content {
    ui::text(content).into()
}

// --- inline ------------------------------------------------------------

#[test]
fn a_calculator_style_inline_decodes_whole() {
    let tree = inline_json(
        ui::inline("result", "4", ui::content::value("4", "2+2"))
            .primary("Copy to Clipboard", "copy")
            .copy("copy")
            .scored(1000),
    );
    let checked = valid_inline(&tree);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let inline = checked.value;
    assert_eq!(inline.key, "result");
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
    let tree = inline_json(
        ui::inline("result", "4", ui::content::value("4", "2+2"))
            .primary("Copy to Clipboard", "copy")
            .scored(700),
    );
    let inline = valid_inline(&tree).value;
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
fn a_blank_title_refuses_the_inline() {
    for title in ["", "   ", "\u{200b}\u{202e}", "\n"] {
        let inline = ui::inline::<Msg>("answer", title, text_content("x")).scored(1);
        assert_eq!(
            inline_refusal(inline).kind,
            RefusalKind::BlankTitle,
            "title {title:?}"
        );
    }
}

#[test]
fn an_inline_without_a_title_has_a_blank_one() {
    let tree = json(
        r#"{"score":1,"inline":{"key":"answer","content":{"kind":{"ts.text":{"text":"x"}}}}}"#,
    );
    assert_eq!(refusal_of_inline(&tree).kind, RefusalKind::BlankTitle);
}

#[test]
fn the_title_is_cleaned_and_cut_like_a_line() {
    let title = format!("a\u{7}b{}", "c".repeat(300));
    let checked = valid_inline(&inline_json(
        ui::inline::<Msg>("answer", title, text_content("x")).scored(1),
    ));
    assert!(checked.value.title.starts_with("ab"));
    assert_eq!(checked.value.title.chars().count(), 256);
    assert_eq!(kinds(&checked), [DiagnosticKind::TextCut]);
}

#[test]
fn an_inline_needs_a_usable_key() {
    for key in ["", "\u{200b}", &"k".repeat(129)] {
        let inline = ui::inline::<Msg>(key, "4", text_content("x")).scored(1);
        assert_eq!(
            inline_refusal(inline).kind,
            RefusalKind::MissingKey,
            "key {key:?}"
        );
    }
}

#[test]
fn a_part_of_the_inline_the_types_need_refuses_with_its_name() {
    let content = r#"{"kind":{"ts.text":{"text":"x"}}}"#;
    let cases = [
        (
            "no key",
            format!(r#"{{"score":1,"inline":{{"title":"4","content":{content}}}}}"#),
            "inline.inline: missing field `key`",
        ),
        (
            "no content",
            r#"{"score":1,"inline":{"key":"answer","title":"4"}}"#.to_owned(),
            "inline.inline: missing field `content`",
        ),
        (
            "a negative score",
            format!(
                r#"{{"score":-5,"inline":{{"key":"answer","title":"4","content":{content}}}}}"#
            ),
            "inline.score: ",
        ),
        (
            "a score past u32",
            format!(
                r#"{{"score":4294967296,"inline":{{"key":"answer","title":"4","content":{content}}}}}"#
            ),
            "inline.score: ",
        ),
        (
            "content that is no node",
            r#"{"score":1,"inline":{"key":"answer","title":"4","content":5}}"#.to_owned(),
            "inline.inline.content: ",
        ),
    ];
    for (case, text, start) in cases {
        let refusal = refusal_of_inline(&json(text));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{case}");
        assert!(
            refusal.detail.starts_with(start),
            "{case}: {}",
            refusal.detail
        );
    }
}

#[test]
fn a_missing_score_is_zero() {
    let tree = json(
        r#"{"inline":{"key":"answer","title":"4","content":{"kind":{"ts.text":{"text":"x"}}}}}"#,
    );
    assert_eq!(valid_inline(&tree).value.score, 0);
}

#[test]
fn the_score_is_clamped_to_0_through_1000() {
    for (given, expected) in [(1500, 1000), (1000, 1000), (0, 0), (u32::MAX, 1000)] {
        let tree = inline_json(answer(text_content("x")).scored(given));
        assert_eq!(valid_inline(&tree).value.score, expected, "given {given}");
    }
}

#[test]
fn kinds_that_arrive_with_a_later_step_refuse_the_inline() {
    let cases: [(&str, model::Content); 2] = [
        ("ts.scroll", ui::scroll("s", ui::text("x")).into()),
        ("ts.group", ui::group("g").child(ui::text("x")).into()),
    ];
    for (kind, content) in cases {
        let refusal = inline_refusal(answer(content).scored(1));
        assert_eq!(refusal.kind, RefusalKind::LaterStep, "{kind}");
    }
}

#[test]
fn kinds_that_do_not_belong_in_an_inline_refuse_it() {
    let list = || ui::list::<Never>("l");
    let cases: Vec<(&str, model::Content)> = vec![
        ("ts.collection", list().into()),
        ("ts.empty", ui::empty("e").into()),
        ("ts.status", ui::status("s").into()),
        ("ts.detail", ui::detail("a", ui::text("x")).into()),
        (
            "ts.split",
            ui::split(ui::Share::default(), ui::text("a"), ui::text("b")).into(),
        ),
        (
            "ts.inline",
            ui::inline::<Never>("i", "t", text_content("x")).into(),
        ),
        (
            "a collection below a stack",
            ui::vstack().child(list()).into(),
        ),
    ];
    for (case, content) in cases {
        let refusal = inline_refusal(answer(content).scored(1));
        assert_eq!(refusal.kind, RefusalKind::MisplacedKind, "{case}");
    }
}

#[test]
fn an_action_command_over_4_kib_refuses_the_inline() {
    let over = "c".repeat(4097);
    let at_cap = "c".repeat(4096);
    let inline = |command: &str| {
        answer(text_content("x"))
            .primary("Go", command.to_owned().leak() as Msg)
            .scored(1)
    };
    assert_eq!(
        inline_refusal(inline(&over)).kind,
        RefusalKind::ActionTooLarge
    );
    valid_inline(&inline_json(inline(&at_cap)));
}

#[test]
fn an_action_without_its_command_refuses_with_its_slot_named() {
    let tree = json(
        r#"{"score":1,"inline":{"key":"answer","title":"4",
            "content":{"kind":{"ts.text":{"text":"x"}}},
            "actions":{"secondary":{"label":"Open"}}}}"#,
    );
    let refusal = refusal_of_inline(&tree);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal
            .detail
            .starts_with("inline.inline.actions.secondary: "),
        "{}",
        refusal.detail
    );
    assert!(
        refusal.detail.contains("missing field `command`"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_slot_without_a_label_keeps_its_command() {
    let tree = inline_json(
        answer(text_content("x"))
            .copy("copy")
            .reveal(Action::labeled("Show", "reveal"))
            .scored(1),
    );
    let checked = valid_inline(&tree);
    let actions = &checked.value.actions;
    assert_eq!(actions.secondary, None);
    assert_eq!(actions.copy, Some(Action::new("copy".to_owned())));
    assert_eq!(
        actions.reveal,
        Some(Action::labeled("Show", "reveal".to_owned()))
    );
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn every_slot_name_is_read() {
    let inline = answer(text_content("x"))
        .primary("Go", "primary")
        .secondary("Go", "secondary")
        .copy("copy")
        .reveal(Action::new("reveal"))
        .delete(Action::new("delete"))
        .open_settings(Action::new("open-settings"))
        .scored(1);
    let actions = valid_inline(&inline_json(inline)).value.actions;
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
    let tree = inline_json(answer(text_content(&"a".repeat(5000))).scored(1));
    let checked = valid_inline(&tree);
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
    let checked = valid_inline(&inline_json(answer(tall).scored(1)));
    assert_eq!(kinds(&checked), [DiagnosticKind::TallerThanFrame]);

    let short = answer(ui::content::value("4", "2+2")).scored(1);
    assert!(valid_inline(&inline_json(short)).diagnostics.is_empty());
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
fn the_resolver_reaches_the_icons_inside_an_inline() {
    let content: model::Content = ui::vstack().child(ui::icon(Icon::Emoji("x".into()))).into();
    let tree = inline_json(answer(content).scored(1));
    let mut resolve = Icons::new(|icon| match icon {
        Icon::Emoji(text) => Some(text.len()),
        _ => None,
    });
    let resolved = validate_inline_with(&tree, &Caps::HOST, &mut resolve)
        .expect("a valid inline")
        .value;
    let ValidKind::Stack { children, .. } = &resolved.content.kind else {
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

fn row(key: &str, title: &str) -> torchsnap_gadget_ui::Scored<Msg> {
    ui::item::<Msg>(key, title).scored(0)
}

fn titles_of(checked: &Checked<model::ValidResults<Icon>>) -> Vec<&str> {
    checked
        .value
        .items
        .iter()
        .map(|item| item.title.as_str())
        .collect()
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
    let checked = valid_results(&encoded.tree);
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
    let results = valid_results(&encoded.tree).value;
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
    assert!(valid_results(&encoded.tree).value.items.is_empty());
}

#[test]
fn a_results_tree_without_its_items_refuses_with_the_field_named() {
    let refusal = refusal_of_results(&json("{}"));
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.starts_with("results: missing field `items`"),
        "{}",
        refusal.detail
    );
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
    let keys: Vec<String> = valid_results(&encoded.tree)
        .value
        .items
        .into_iter()
        .map(|item| item.key)
        .collect();
    assert_eq!(keys, ["good", "after"]);
}

#[test]
fn an_item_without_a_usable_title_or_key_is_dropped() {
    let tree = results_json(&[
        row("blank", "\u{200b}"),
        row("none", ""),
        row(&"k".repeat(129), "Long key"),
        row("", "Empty key"),
        row("kept", "Kept"),
    ]);
    let checked = valid_results(&tree);
    let keys: Vec<&str> = checked.value.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["kept"]);
    assert_eq!(
        kinds(&checked),
        [
            DiagnosticKind::MissingProperty,
            DiagnosticKind::MissingProperty,
            DiagnosticKind::KeyRejected,
            DiagnosticKind::KeyRejected
        ]
    );
}

#[test]
fn a_row_the_types_cannot_hold_refuses_the_results_with_its_place() {
    let cases = [
        (
            "a row without its key",
            r#"{"items":[{"item":{"title":"A"}},{"item":{"key":"b","title":"B"}}]}"#,
            "results.items[0].item: missing field `key`",
        ),
        (
            "a row without its item",
            r#"{"items":[{"score":1}]}"#,
            "results.items[0]: missing field `item`",
        ),
        (
            "a negative score",
            r#"{"items":[{"score":-1,"item":{"key":"a","title":"A"}}]}"#,
            "results.items[0].score: ",
        ),
        (
            "a score past u32",
            r#"{"items":[{"score":4294967296,"item":{"key":"a","title":"A"}}]}"#,
            "results.items[0].score: ",
        ),
        (
            "an icon of an unknown kind",
            r#"{"items":[{"item":{"key":"a","title":"A","icon":{"cursor":"x"}}}]}"#,
            "results.items[0].item.icon: ",
        ),
    ];
    for (case, text, start) in cases {
        let refusal = refusal_of_results(&json(text));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{case}");
        assert!(
            refusal.detail.starts_with(start),
            "{case}: {}",
            refusal.detail
        );
    }
}

#[test]
fn a_duplicate_item_key_drops_the_later_item() {
    let tree = results_json(&[row("a", "First"), row("a", "Second"), row("b", "Third")]);
    let checked = valid_results(&tree);
    assert_eq!(titles_of(&checked), ["First", "Third"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::DuplicateKey]);
}

#[test]
fn items_over_512_are_cut() {
    let rows =
        |count: usize| -> Vec<_> { (0..count).map(|n| row(&format!("k{n}"), "T")).collect() };
    let checked = valid_results(&results_json(&rows(513)));
    assert_eq!(checked.value.items.len(), 512);
    assert_eq!(kinds(&checked), [DiagnosticKind::ChildrenCut]);
    assert!(
        valid_results(&results_json(&rows(512)))
            .diagnostics
            .is_empty()
    );
}

#[test]
fn an_item_score_is_a_u32_that_defaults_to_zero() {
    let score_of = |text: &str| {
        let tree = json(format!(
            r#"{{"items":[{{{text}"item":{{"key":"a","title":"A"}}}}]}}"#
        ));
        valid_results(&tree).value.items[0].score
    };
    assert_eq!(score_of(r#""score":5,"#), 5);
    assert_eq!(score_of(r#""score":4294967295,"#), u32::MAX);
    assert_eq!(score_of(""), 0);
}

#[test]
fn an_item_command_over_4_kib_drops_that_item_only() {
    let command = |length: usize| "c".repeat(length).leak() as Msg;
    let tree = results_json(&[
        ui::item("big", "Big")
            .primary("Go", command(4097))
            .scored(0),
        ui::item("fine", "Fine")
            .primary("Go", command(4096))
            .scored(0),
    ]);
    let checked = valid_results(&tree);
    let keys: Vec<&str> = checked.value.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["fine"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::ActionTooLarge]);
}

#[test]
fn item_highlights_outside_their_text_are_dropped() {
    let item = ui::item::<Msg>("a", "abc")
        .subtitle("xy")
        .title_highlights(vec![0, 3, 9])
        .subtitle_highlights(vec![1, 2])
        .scored(0);
    let checked = valid_results(&results_json(&[item]));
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
fn accessories_on_a_result_row_are_ignored_with_a_diagnostic() {
    let rows = [ui::item::<u8>("a", "A")
        .accessory(ui::Accessory::text("x"))
        .scored(1)];
    let encoded = model::encode_results(&rows, |_| unreachable!("no actions"));
    let checked = valid_results(&encoded.tree);
    assert_eq!(checked.value.items().len(), 1);
    assert_eq!(kinds(&checked), [DiagnosticKind::ViewOnly]);
}

#[test]
fn a_destructive_flag_on_a_result_row_reaches_the_launcher() {
    let rows = [ui::item("a", "A")
        .delete(Action::new("remove").destructive())
        .scored(1)];
    let encoded = model::encode_results(&rows, |message: &&str| Ok(message.to_string()));
    let checked = valid_results(&encoded.tree);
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
    let checked = valid_results(&encoded.tree);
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
    let tree = inline_json(
        ui::inline("result", "4", ui::text("4"))
            .copy(Action::new("copy").destructive())
            .scored(900),
    );
    let checked = valid_inline(&tree);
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
fn the_resolver_reaches_the_rows_icons() {
    let rows = vec![
        ui::item::<Msg>("a", "A")
            .icon(Icon::Emoji("x".into()))
            .scored(1),
    ];
    let mut resolve = Icons::new(|_| None::<u8>);
    let resolved = validate_results_with(&results_json(&rows), &Caps::HOST, &mut resolve)
        .expect("valid rows")
        .value;
    assert_eq!(resolved.items()[0].icon(), None);
}

#[test]
fn a_fact_value_is_text_or_time_in_an_inline_too() {
    let content: model::Content = ui::facts([("When", FactValue::from(ui::time(5)))]).into();
    let checked = valid_inline(&inline_json(answer(content).scored(1)));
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
