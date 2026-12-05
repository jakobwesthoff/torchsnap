// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde_json::json;

#[test]
fn the_settings_stats_reply_lists_the_history_entries_as_a_row() {
    assert_eq!(
        serde_json::Value::from(settings_stats_reply(1234)),
        json!({ "rows": [{ "label": "History entries", "value": "1234" }] })
    );
}

fn row(id: &str, expression: &str, result: &str, result_type: &'static str) -> HistoryRow {
    HistoryRow {
        id: id.into(),
        expression: expression.into(),
        result: result.into(),
        result_type,
        computed_at_unix: 1_700_000_000,
    }
}

#[test]
fn history_rows_copy_on_enter_and_on_cmd_c_and_show_details_on_cmd_enter() {
    let item = history_item(&row("1", "6*7", "42", "number"));
    let actions = item.actions();
    let command = CalcMsg::Copy {
        expression: "6*7".into(),
        result: "42".into(),
        result_type: "number".into(),
    };
    let primary = actions.primary.as_ref().expect("primary copies");
    assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
    assert_eq!(primary.command, command);
    let copy = actions.copy.as_ref().expect("copy slot filled");
    assert_eq!(copy.label, None);
    assert_eq!(copy.command, command);
    let details = actions.secondary.as_ref().expect("details");
    assert_eq!(details.label.as_deref(), Some("Show Details"));
    assert_eq!(details.command, CalcMsg::ShowEntry("1".into()));
}

// ----- the gadget against the fakes ----------------------

use torchsnap_gadget_sdk::logging::Level;
use torchsnap_gadget_sdk::testing::{self, Fakes};

fn started() -> testing::TestGadget<CalculatorPlugin> {
    testing::start::<CalculatorPlugin>().expect("the calculator starts")
}

/// The titles of the calculator view's history, as a fresh `=` lists it.
fn history_titles(gadget: &testing::TestGadget<CalculatorPlugin>) -> Vec<String> {
    let session = testing::open::<CalcView>(gadget, OpenRequest::new("")).expect("the view opens");
    let titles = session
        .item_titles()
        .into_iter()
        .map(str::to_owned)
        .collect();
    session.close();
    titles
}

fn copy(expression: &str, result: &str) -> GadgetEvent<Command> {
    GadgetEvent::Msg(Command::Copy {
        expression: expression.into(),
        result: result.into(),
        result_type: "number".into(),
    })
}

fn errors() -> Vec<String> {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| record.level as u8 == Level::Error as u8)
        .map(|record| record.message)
        .collect()
}

fn settings_of(gadget: &mut testing::TestGadget<CalculatorPlugin>) -> (bool, bool, u32) {
    testing::with_gadget(gadget, |calculator| {
        (
            calculator.heuristic_enabled,
            calculator.history_enabled,
            calculator.retention_days,
        )
    })
}

#[test]
fn start_reads_the_settings_the_host_holds() {
    assert_eq!(settings_of(&mut started()), (true, true, 30));
    let mut gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
        fakes.set_setting("historyEnabled", "false");
        fakes.set_setting("retentionDays", "7");
    })
    .expect("starts");
    assert_eq!(settings_of(&mut gadget), (true, false, 7));
}

#[test]
fn a_changed_setting_reaches_the_value() {
    let mut gadget = started();
    for (key, value) in [
        ("heuristicEnabled", serde_json::json!(false)),
        ("historyEnabled", serde_json::json!(false)),
        ("retentionDays", serde_json::json!(90)),
    ] {
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::SettingChanged {
                key: key.into(),
                value,
            },
        );
        assert!(cmd.effects().is_empty());
    }
    assert_eq!(settings_of(&mut gadget), (false, false, 90));
}

#[test]
fn a_setting_of_the_wrong_type_or_an_unknown_key_changes_nothing() {
    let mut gadget = started();
    for (key, value) in [
        ("historyEnabled", serde_json::json!("yes")),
        ("retentionDays", serde_json::json!(-3)),
        ("somethingElse", serde_json::json!(true)),
    ] {
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingChanged {
                key: key.into(),
                value,
            },
        );
    }
    assert_eq!(settings_of(&mut gadget), (true, true, 30));
}

#[test]
fn a_search_behind_any_prefix_takes_no_part() {
    let gadget = started();
    for prefix in ["?", "="] {
        assert!(
            testing::query_with_prefix(&gadget, prefix, "6*7")
                .0
                .is_nothing(),
            "{prefix}"
        );
    }
}

/// The inline view of the answer to `query`, as the host takes it.
fn inline_of(
    gadget: &testing::TestGadget<CalculatorPlugin>,
    query: &str,
) -> testing::ValidInline<Icon> {
    let (response, _) = testing::query(gadget, query);
    assert!(response.rows().is_empty(), "the answer has no rows");
    testing::validate(&response)
        .expect("the host takes the answer")
        .inline
        .unwrap_or_else(|| panic!("{query:?} answers an inline view"))
}

#[test]
fn math_without_a_prefix_answers_with_its_value_above_the_results() {
    let gadget = started();

    let inline = inline_of(&gadget, "2+2");

    assert_eq!((inline.key(), inline.title()), ("result", "4"));
    assert_eq!(inline.score(), 1_000);
    assert_eq!(testing::content_text(inline.content()), ["4", "2+2"]);
    let actions = inline.actions();
    let primary = actions.primary.as_ref().expect("Enter copies");
    assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
    assert!(actions.copy.is_some(), "Cmd+C copies");
    assert_eq!(
        actions
            .secondary
            .as_ref()
            .and_then(|open| open.label.as_deref()),
        Some("Open in Calculator")
    );
}

#[test]
fn a_comparison_answers_true_or_false_in_the_accent_tone() {
    let gadget = started();

    let inline = inline_of(&gadget, "2<3");

    assert_eq!(inline.title(), "true");
    let testing::ValidKind::Stack { children, .. } = inline.content().kind() else {
        panic!("the value and its expression stand in a stack");
    };
    let testing::ValidKind::Text { tone, .. } = children[0].kind() else {
        panic!("the value is a text");
    };
    assert_eq!(*tone, ui::Tone::Accent);
}

#[test]
fn a_number_answers_in_the_normal_tone() {
    let gadget = started();
    let inline = inline_of(&gadget, "6*7");
    let testing::ValidKind::Stack { children, .. } = inline.content().kind() else {
        panic!("the value and its expression stand in a stack");
    };
    let testing::ValidKind::Text { tone, .. } = children[0].kind() else {
        panic!("the value is a text");
    };
    assert_eq!(*tone, ui::Tone::Normal);
}

#[test]
fn text_that_is_no_math_or_does_not_evaluate_takes_no_part() {
    let gadget = started();
    // The second looks like math to the heuristic but does not
    // evaluate; the calculator shows nothing rather than an error.
    for query in ["hello", "2+2+"] {
        assert!(testing::query(&gadget, query).0.is_nothing(), "{query}");
    }
}

#[test]
fn with_the_heuristic_off_math_takes_no_part() {
    let gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
        fakes.set_setting("heuristicEnabled", "false");
    })
    .expect("starts");
    assert!(testing::query(&gadget, "2+2").0.is_nothing());
}

#[test]
fn enter_on_a_comparison_copies_it_and_records_it_as_a_boolean() {
    let mut gadget = started();
    let (response, _) = testing::query(&gadget, "2<3");
    let enter = response
        .inline
        .as_ref()
        .and_then(|inline| inline.inline.actions().primary.as_ref())
        .map(|action| action.command.clone())
        .expect("the inline view runs on Enter");

    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(enter));

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("true"));
    let rows = sql_storage::connection()
        .query("SELECT expression, result_type FROM calc_history", &[])
        .expect("the history reads");
    let recorded: Vec<(Option<String>, Option<String>)> = rows
        .iter()
        .map(|columns| (expect_text(columns.first()), expect_text(columns.get(1))))
        .collect();
    assert_eq!(
        recorded,
        [(Some("2<3".to_owned()), Some("boolean".to_owned()))]
    );
}

#[test]
fn the_inline_view_is_the_value_over_its_expression() {
    let copy = r#"{"Copy":{"expression":"2+2","result":"4","result_type":"number"}}"#;
    let open = r#"{"OpenCalculator":"2+2"}"#;
    let expected = serde_json::json!({
        "score": 1000,
        "inline": {
            "key": "result",
            "title": "4",
            "actions": {
                "primary": {"label": "Copy to Clipboard", "command": copy},
                "secondary": {"label": "Open in Calculator", "command": open},
                "copy": {"command": copy}
            },
            "content": {"kind": {"ts.stack": {
                "axis": "vertical",
                "gap": "medium",
                "align": "start",
                "children": [
                    {"kind": {"ts.text": {"text": "4", "style": "display", "tone": "normal"}}},
                    {"kind": {"ts.text": {"text": "2+2", "style": "caption", "tone": "muted"}}}
                ]
            }}}
        }
    });
    let gadget = started();
    let (response, _) = testing::query(&gadget, "2+2");
    let inline = response.inline.as_ref().expect("an inline view");
    assert_eq!(
        testing::dump(inline),
        serde_json::to_string_pretty(&expected).expect("a JSON value writes") + "\n"
    );
}

#[test]
fn the_manifest_asks_for_the_inline_view() {
    let manifest = include_str!("../manifest.toml");
    let permissions = manifest
        .split("[permissions]")
        .nth(1)
        .and_then(|rest| rest.split("\n[").next())
        .expect("the manifest has a permissions table");
    assert!(
        permissions
            .lines()
            .any(|line| line.trim() == "inline-view = true"),
        "{permissions}"
    );
}

#[test]
fn copying_a_history_row_writes_the_clipboard_records_it_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, copy("2+2", "4"));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
    assert_eq!(history_titles(&gadget), ["2+2"]);
}

#[test]
fn with_history_off_a_copy_is_not_recorded_and_the_view_lists_nothing() {
    let mut gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
        fakes.set_setting("historyEnabled", "false");
    })
    .expect("starts");
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
    assert!(history_titles(&gadget).is_empty());
    assert_eq!(stats_rows(&gadget)["rows"][0]["value"], "0");
}

#[test]
fn a_failing_clipboard_shows_the_error_and_records_nothing() {
    let mut gadget = started();
    Fakes::current().fail_clipboard(true);
    let cmd = testing::update(&mut gadget, copy("2+2", "4"));
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => {
            assert!(text.starts_with("copy to clipboard: "), "{text}")
        }
        other => panic!("expected the failure message, got {other:?}"),
    }
    assert!(errors().is_empty());
    assert!(history_titles(&gadget).is_empty());
}

fn stats_rows(gadget: &testing::TestGadget<CalculatorPlugin>) -> serde_json::Value {
    serde_json::Value::from(testing::stats(gadget, "stats").expect("the stats item answers"))
}

#[test]
fn the_statistics_item_counts_the_history_entries() {
    let mut gadget = started();
    assert_eq!(
        stats_rows(&gadget),
        json!({ "rows": [{ "label": "History entries", "value": "0" }] })
    );
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    let _ = testing::update(&mut gadget, copy("6*7", "42"));
    assert_eq!(
        stats_rows(&gadget),
        json!({ "rows": [{ "label": "History entries", "value": "2" }] })
    );
}

#[test]
fn a_statistics_item_the_calculator_does_not_declare_is_an_error() {
    let gadget = started();
    assert_eq!(
        testing::stats(&gadget, "settings_nope").map(|_| ()),
        Err("gadget has no statistics: settings_nope".to_string())
    );
}

#[test]
fn the_clear_action_empties_the_history_and_has_nothing_to_say() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear-history".into()),
    );
    assert!(cmd.effects().is_empty(), "{cmd:?}");
    assert!(history_titles(&gadget).is_empty());
    assert_eq!(
        stats_rows(&gadget),
        json!({ "rows": [{ "label": "History entries", "value": "0" }] })
    );
}

#[test]
fn the_clear_action_works_while_the_history_is_switched_off() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "historyEnabled".into(),
            value: json!(false),
        },
    );
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear-history".into()),
    );
    assert_eq!(
        stats_rows(&gadget),
        json!({ "rows": [{ "label": "History entries", "value": "0" }] })
    );
}

#[test]
fn a_clear_that_fails_returns_its_reason_as_a_message_and_logs_no_error() {
    let mut gadget = started();
    sql_storage::connection()
        .execute("DROP TABLE calc_history", &[])
        .expect("drops");
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear-history".into()),
    );
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => assert!(text.starts_with("delete: "), "{text}"),
        other => panic!("expected the failure message, got {other:?}"),
    }
    assert!(errors().is_empty());
}

#[test]
fn an_action_the_calculator_does_not_declare_says_so() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("settings_nope".into()),
    );
    assert_eq!(
        cmd.effects(),
        [Effect::ShowMessage(
            "unknown settings action: settings_nope".into()
        )]
    );
}

#[test]
fn the_retention_task_deletes_only_the_rows_older_than_the_setting() {
    let mut gadget = started();
    let db = sql_storage::connection();
    db.execute(
        "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
             VALUES ('old', 'old', '1', 'number', '2000-01-01T00:00:00.000Z', 'h1')",
        &[],
    )
    .expect("inserts the old row");
    let _ = testing::update(&mut gadget, copy("fresh", "2"));
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Scheduled("retention-cleanup".into()),
    );
    assert!(cmd.effects().is_empty());
    assert_eq!(history_titles(&gadget), ["fresh"]);
}

#[test]
fn a_retention_task_that_cannot_run_reports_an_error() {
    let mut gadget = started();
    sql_storage::connection()
        .execute("DROP TABLE calc_history", &[])
        .expect("drops");
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Scheduled("retention-cleanup".into()),
    );
    let _ = testing::update(&mut gadget, GadgetEvent::Scheduled("nightly".into()));
    let reported = errors();
    assert!(
        reported.iter().any(|m| m.contains("delete expired")),
        "{reported:?}"
    );
    assert!(
        reported.iter().any(|m| m.contains("unknown task: nightly")),
        "{reported:?}"
    );
}

#[test]
fn history_rows_show_the_expression_over_its_result() {
    let item = history_item(&row("7", "6*7", "42", "number"));
    assert_eq!(item.key(), "7");
    assert_eq!(item.title_text(), "6*7");
    assert_eq!(item.subtitle_text(), Some("42"));
    assert_eq!(item.icon_ref(), Some(&Icon::HeroIcon("clock".into())));
}

#[test]
fn result_kind_keeps_booleans_and_treats_everything_else_as_number() {
    assert_eq!(result_kind("boolean"), "boolean");
    assert_eq!(result_kind("number"), "number");
    assert_eq!(result_kind(""), "number");
    assert_eq!(result_kind("Boolean"), "number");
}

#[test]
fn basic_arithmetic() {
    let r = evaluate("2 + 3").unwrap();
    assert_eq!(r.value, "5");
    assert_eq!(r.result_type, "number");
}

// The pinned evalexpr release parses hex literals but not binary or
// octal ones. These tests pin that set, so a dependency change that
// alters it fails here.
#[test]
fn hex_literals_evaluate() {
    let r = evaluate("0xff + 1").unwrap();
    assert_eq!(r.value, "256");
}

#[test]
fn binary_literals_are_rejected() {
    assert!(evaluate("0b101").is_err());
}

#[test]
fn octal_literals_are_rejected() {
    assert!(evaluate("0o17").is_err());
}

#[test]
fn float_division() {
    let r = evaluate("1 / 2").unwrap();
    assert_eq!(r.value, "0.5");
}

#[test]
fn integer_display() {
    let r = evaluate("2^3").unwrap();
    assert_eq!(r.value, "8");
}

#[test]
fn boolean_comparison() {
    let r = evaluate("4 > 2").unwrap();
    assert_eq!(r.value, "true");
    assert_eq!(r.result_type, "boolean");
}

#[test]
fn intra_expression_variables() {
    let r = evaluate("a = 5; a + 1").unwrap();
    assert_eq!(r.value, "6");
}

#[test]
fn math_function() {
    let r = evaluate("sqrt(144)").unwrap();
    assert_eq!(r.value, "12");
}

#[test]
fn incomplete_expression() {
    assert!(evaluate("3+").is_err());
}

#[test]
fn parse_error() {
    assert!(evaluate("abc").is_err());
}

#[test]
fn scientific_notation_large() {
    let r = evaluate("10^16").unwrap();
    assert!(
        r.value.contains('e'),
        "expected scientific notation: {}",
        r.value
    );
}

#[test]
fn heuristic_binary_op() {
    assert!(try_extract_math("20+24").is_some());
    assert!(try_extract_math("3 * 4").is_some());
}

#[test]
fn heuristic_comparison() {
    assert!(try_extract_math("4 > 2").is_some());
    assert!(try_extract_math("1 == 1").is_some());
}

#[test]
fn heuristic_math_fn() {
    assert!(try_extract_math("sin(20)").is_some());
    assert!(try_extract_math("sqrt(144)").is_some());
}

#[test]
fn heuristic_paren_expr() {
    assert!(try_extract_math("(3+4)*2").is_some());
}

#[test]
fn heuristic_no_match_bare_number() {
    assert!(try_extract_math("2024").is_none());
}

#[test]
fn heuristic_no_match_unary_minus() {
    assert!(try_extract_math("-5").is_none());
}

#[test]
fn heuristic_no_match_app_name() {
    assert!(try_extract_math("VS Code 2").is_none());
}

#[test]
fn heuristic_no_match_version_string() {
    assert!(try_extract_math("v1.2.3").is_none());
}

// ----- the views ------------------------------------------

fn calc_view(
    gadget: &testing::TestGadget<CalculatorPlugin>,
    query: &str,
) -> testing::TestSession<CalcView> {
    testing::open::<CalcView>(gadget, OpenRequest::new(query)).expect("the view opens")
}

/// Writes `count` history rows, the newest last, as copies would.
fn seed_history(count: usize) {
    let db = sql_storage::connection();
    for index in 0..count {
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
                 VALUES (?, ?, ?, 'number', strftime('%Y-%m-%dT%H:%M:%fZ', '2024-01-01', ?), ?)",
            &[
                SqlValue::Text(format!("id{index:04}")),
                SqlValue::Text(format!("{index}+0")),
                SqlValue::Text(index.to_string()),
                SqlValue::Text(format!("+{index} seconds")),
                SqlValue::Text(format!("hash{index}")),
            ],
        )
        .expect("a history row inserts");
    }
}

#[test]
fn the_calculator_has_no_search_prefix_and_its_view_takes_equals() {
    assert!(<CalculatorPlugin as Gadget>::PREFIXES.is_empty());
    let views = <CalculatorPlugin as torchsnap_gadget_sdk::GadgetViews>::views();
    let prefixes: Vec<(&str, Option<&str>)> = views
        .iter()
        .map(|view| (view.name.as_str(), view.prefix.as_deref()))
        .collect();
    assert_eq!(prefixes, [("calc", Some("=")), ("entry", None)]);
}

#[test]
fn typing_an_expression_shows_its_result_first() {
    let gadget = started();
    let mut session = calc_view(&gadget, "");
    assert!(session.tree().inline().is_none(), "nothing typed yet");

    let _ = session.query("6*7");

    let inline = session.tree().inline().expect("the result");
    assert_eq!((inline.key(), inline.title()), ("result", "42"));
    assert!(
        session.outline()[0].starts_with("option \"42"),
        "the first stop"
    );
}

#[test]
fn an_expression_that_does_not_evaluate_shows_its_error_as_a_stop_without_actions() {
    let gadget = started();
    let session = calc_view(&gadget, "2+");
    let inline = session.tree().inline().expect("the error");
    assert_eq!(inline.key(), "error");
    assert!(inline.actions().primary.is_none());
}

#[test]
fn copying_from_the_view_dismisses_and_records_the_history() {
    let gadget = started();
    let mut session = calc_view(&gadget, "6*7");

    let cmd = session.run_slot("result", Slot::Primary);

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("42"));
    session.close();
    assert_eq!(history_titles(&gadget), ["6*7"]);
}

#[test]
fn a_history_row_opens_the_entry_view_on_top() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("1+1", "2"));
    let mut session = calc_view(&gadget, "");
    let key = session.item_keys()[0].to_owned();

    let cmd = session.run_slot(&key, Slot::Secondary);

    assert_eq!(
        cmd.effects(),
        [Effect::OpenView(
            ViewRequest::new::<EntryView>().argument(key.clone())
        )]
    );
    session.close();
    let entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key))
        .expect("the entry view opens");
    assert_eq!(entry.tree().inline().expect("the result").title(), "2");
}

#[test]
fn copying_a_result_from_the_entry_view_dismisses_the_launcher() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("1+1", "2"));
    let key = calc_view(&gadget, "").item_keys()[0].to_owned();
    let mut entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key))
        .expect("the entry view opens");

    let cmd = entry.run_slot("result", Slot::Copy);

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("2"));
}

#[test]
fn the_whole_history_is_listed_newest_first_for_the_matcher() {
    let gadget = started();
    seed_history(150);
    let session = calc_view(&gadget, "");
    let collection = session.collection().expect("the history list");
    assert_eq!(collection.total(), 150);
    assert_eq!(
        collection.filter(),
        testing::Filter::Matcher,
        "the host filters it"
    );
    assert_eq!(session.items()[0].key(), "id0149", "the newest first");
}

#[test]
fn at_most_a_lists_worth_of_history_is_read() {
    let gadget = started();
    seed_history(600);
    let session = calc_view(&gadget, "");
    assert_eq!(session.collection().expect("the history list").total(), 512);
}

#[test]
fn a_stored_boolean_reaches_the_row_and_the_entry_view() {
    let mut gadget = started();
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::Copy {
            expression: "2<3".into(),
            result: "true".into(),
            result_type: "boolean".into(),
        }),
    );
    let session = calc_view(&gadget, "");
    let item = session.items()[0];
    assert_eq!(
        item.actions()
            .primary
            .as_ref()
            .map(|action| action.command.clone()),
        Some(
            serde_json::to_string(&CalcMsg::Copy {
                expression: "2<3".into(),
                result: "true".into(),
                result_type: "boolean".into(),
            })
            .expect("encodes")
        )
    );
}

#[test]
fn the_inline_from_search_offers_open_in_calculator() {
    let mut gadget = started();
    let (response, _) = testing::query(&gadget, "2+2");
    let open = response
        .inline
        .as_ref()
        .and_then(|inline| inline.inline.actions().secondary.as_ref())
        .map(|action| action.command.clone())
        .expect("a secondary action");

    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(open));

    assert_eq!(
        cmd.effects(),
        [Effect::OpenView(
            ViewRequest::new::<CalcView>().query("2+2")
        )]
    );
}

#[test]
fn removing_an_entry_closes_the_entry_view() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("1+1", "2"));
    let key = calc_view(&gadget, "").item_keys()[0].to_owned();
    let mut entry =
        testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key.clone()))
            .expect("the entry view opens");

    let cmd = entry.run_slot("result", Slot::Delete);

    assert_eq!(cmd.effects(), [Effect::CloseView]);
    assert!(history_titles(&gadget).is_empty());
}

#[test]
fn an_entry_deleted_meanwhile_shows_the_empty_state() {
    let gadget = started();
    let entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument("gone"))
        .expect("the entry view opens");
    assert_eq!(
        entry.outline(),
        ["option \"This calculation is no longer in the history\" 1 of 1"]
    );
}

#[test]
fn clearing_the_history_notifies_open_calc_views() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("1+1", "2"));
    let mut session = calc_view(&gadget, "");

    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear-history".into()),
    );

    let notified = Fakes::current().notified();
    assert_eq!(notified.len(), 1, "{notified:?}");
    let _ = session.notify(&CalcMsg::HistoryChanged);
    assert!(
        session.item_keys().is_empty(),
        "the view read the history again"
    );
}

#[test]
fn the_retention_cleanup_notifies_open_calc_views() {
    let mut gadget = started();
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Scheduled("retention-cleanup".into()),
    );
    assert_eq!(Fakes::current().notified().len(), 1);
}

#[test]
fn switching_the_history_off_empties_an_open_view() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("1+1", "2"));
    let mut session = calc_view(&gadget, "");
    assert_eq!(session.item_keys().len(), 1);
    assert_eq!(session.subscriptions(), Sub::setting("historyEnabled"));

    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "historyEnabled".into(),
            value: json!(false),
        },
    );
    let _ = session.setting("historyEnabled", json!(false));

    assert!(session.item_keys().is_empty());
}

#[test]
fn the_calc_view_is_called_calculator() {
    use torchsnap_gadget_sdk::ViewInfo;
    assert_eq!(
        ViewInfo::of::<CalcView>().shown_name(),
        "Calculator",
        "the Settings page names the view by it"
    );
}

/// The empty list's title and description, as the view draws them.
fn empty_state(session: &testing::TestSession<CalcView>) -> (String, Option<String>) {
    let empty = session
        .tree()
        .collection()
        .and_then(|collection| collection.empty())
        .expect("the history list has an empty state");
    (
        empty.title().to_owned(),
        empty.description().map(str::to_owned),
    )
}

#[test]
fn an_empty_history_says_where_copied_results_go() {
    let gadget = started();
    let session = calc_view(&gadget, "");
    assert_eq!(
        empty_state(&session),
        (
            "No calculations yet".to_owned(),
            Some("Copied results show up here".to_owned())
        )
    );
}

#[test]
fn with_history_off_the_empty_list_says_so_and_where_to_turn_it_on() {
    let gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
        fakes.set_setting("historyEnabled", "false");
    })
    .expect("starts");
    let session = calc_view(&gadget, "");
    assert_eq!(
        empty_state(&session),
        (
            "History is off".to_owned(),
            Some("Turn it on in the calculator's settings to keep copied results.".to_owned())
        )
    );
}

#[test]
fn switching_the_history_off_in_an_open_view_changes_its_empty_state() {
    let mut gadget = started();
    let mut session = calc_view(&gadget, "");
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "historyEnabled".into(),
            value: json!(false),
        },
    );
    let _ = session.setting("historyEnabled", json!(false));

    assert_eq!(empty_state(&session).0, "History is off");
}
