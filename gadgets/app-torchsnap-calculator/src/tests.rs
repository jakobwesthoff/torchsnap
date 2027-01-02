// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::eval::*;
use crate::history::*;
use crate::view::*;
use serde_json::json;
use std::time::Duration;
use torchsnap_gadget_sdk::logging::{Level, field};
use torchsnap_gadget_sdk::sql_storage::SqlValue;
use torchsnap_gadget_sdk::testing::{self, Fakes, FromWire};
use torchsnap_gadget_sdk::ui::primitives::{
    ActionableProps, DivProps, IconProps, Layout, TabgroupProps, TextProps, VirtualListProps,
};
use torchsnap_gadget_sdk::ui::tokens::{Align, Axis, Color, IconSize, Step, TextSize, Weight};

/// A tree as the host takes it: every command the JSON the SDK sends.
type Tree = ui::Primitive<String>;

// ----- the trees the tests expect --------------------------

// Built from the kit's components and primitives with the values the
// views are meant to show, so a test compares what the user sees, not
// the code that built it.

fn encoded<M: Serialize>(message: &M) -> String {
    serde_json::to_string(message).expect("a message encodes")
}

fn hero(name: &str) -> Icon {
    Icon::Hero(name.into())
}

fn points(x: f32, y: f32) -> ui::Edges<f32> {
    ui::Edges {
        top: y,
        right: x,
        bottom: y,
        left: x,
    }
}

fn text(content: &str, size: TextSize, weight: Weight, color: Color) -> Tree {
    ui::Primitive::from(TextProps {
        text: ui::Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

/// The answer to an expression: the value large over the expression, 4
/// points apart, the value of a comparison in the accent colour.
fn answer(value: &str, expression: &str, boolean: bool) -> Tree {
    let colour = if boolean {
        Color::Accent(Step::of(11))
    } else {
        Color::Text
    };
    ui::column(ui::Column {
        gap: 4.0,
        ..ui::Column::new(vec![
            text(value, TextSize::ThreeXl, Weight::Semibold, colour),
            text(
                expression,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ])
    })
}

fn calculation(expression: &str, result: &str, kind: ResultKind) -> Calculation {
    Calculation {
        expression: expression.into(),
        result: result.into(),
        kind,
    }
}

fn copy_message(expression: &str, result: &str) -> CalcMsg {
    CalcMsg::Copy(calculation(expression, result, ResultKind::Number))
}

/// Copy to Clipboard on Enter and on Cmd+C.
fn copying(message: &CalcMsg) -> Actions<String> {
    Actions::new()
        .primary("Copy to Clipboard", encoded(message))
        .copy(encoded(message))
}

/// The current result as the view lists it, above the history.
fn result_entry(value: &str, expression: &str) -> Tree {
    ui::list_entry(ui::ListEntry {
        icon: Some(hero("calculator")),
        subtitle: Some(ui::Subtitle::Text(expression.into())),
        actions: copying(&copy_message(expression, value)),
        ..ui::ListEntry::new("result", value)
    })
}

/// A history row: the expression over its result, when it was copied at
/// its end.
fn history_entry(
    id: &str,
    expression: &str,
    result: &str,
    computed_at_unix_seconds: i64,
    title_highlights: Vec<u32>,
    subtitle_highlights: Vec<u32>,
) -> Tree {
    ui::list_entry(ui::ListEntry {
        icon: Some(hero("clock")),
        subtitle: Some(ui::Subtitle::Text(result.into())),
        accessories: vec![ui::Accessory::Time {
            unix_seconds: computed_at_unix_seconds,
        }],
        actions: copying(&copy_message(expression, result))
            .secondary("Show Details", encoded(&CalcMsg::ShowEntry(id.into()))),
        title_highlights,
        subtitle_highlights,
        query_preview: Some(expression.into()),
        ..ui::ListEntry::new(id, expression)
    })
}

const HINT: &str = "Type a math expression, such as 2 + 3 * 4 or sqrt(144)";

fn hint() -> Tree {
    ui::column(ui::Column {
        padding: points(16.0, 12.0),
        ..ui::Column::new(vec![text(
            HINT,
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        )])
    })
}

/// Why `expression` has no value: the danger icon beside the message over
/// the expression.
fn error_notice(message: &str, expression: &str) -> Tree {
    let icon = ui::Primitive::from(IconProps {
        icon: hero("exclamation-circle"),
        size: IconSize::Md,
        color: Color::Danger(Step::of(9)),
        color_in: Default::default(),
        label: None,
    });
    let texts = ui::column(ui::Column {
        gap: 2.0,
        ..ui::Column::new(vec![
            text(message, TextSize::Base, Weight::Regular, Color::Text),
            text(
                expression,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ])
    });
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Start,
            gap: ui::Space::Points(10.0),
            padding: points(16.0, 12.0).map(ui::Space::Points),
            ..Layout::default()
        },
        children: vec![icon, texts],
        ..DivProps::default()
    })
}

fn empty(title: &str, description: Option<&str>) -> Tree {
    ui::empty_state(ui::EmptyState {
        description: description.map(Into::into),
        ..ui::EmptyState::new(title)
    })
}

// ----- reading a tree ------------------------------------

/// Whether `tree` holds `wanted` anywhere, itself included.
fn holds(tree: &Tree, wanted: &Tree) -> bool {
    let mut found = false;
    tree.walk(&mut |node| found |= node == wanted);
    found
}

fn list_of(tree: &Tree) -> Option<&VirtualListProps<Tree>> {
    let mut lists = Vec::new();
    collect_lists(tree, &mut lists);
    lists.into_iter().next()
}

fn collect_lists<'t>(tree: &'t Tree, lists: &mut Vec<&'t VirtualListProps<Tree>>) {
    match tree {
        ui::Primitive::VirtualList(list) => lists.push(list),
        ui::Primitive::Div(div) => div.children.iter().for_each(|c| collect_lists(c, lists)),
        _ => {}
    }
}

/// The children of the view's root, which stacks what stands above the
/// list over the list or its empty state.
fn parts(tree: &Tree) -> &[Tree] {
    let ui::Primitive::Div(root) = tree else {
        panic!("the view's root is a column, got {tree:?}");
    };
    &root.children
}

// ----- the gadget against the fakes ----------------------

fn started() -> testing::TestGadget<CalculatorGadget> {
    testing::start::<CalculatorGadget>().expect("the calculator starts")
}

/// The titles of the calculator view's history, as a fresh `=` lists it.
fn history_titles(gadget: &testing::TestGadget<CalculatorGadget>) -> Vec<String> {
    let session = calc_view(gadget, "");
    let titles = session.item_titles();
    session.close();
    titles
}

fn copy(expression: &str, result: &str) -> GadgetEvent<Command> {
    GadgetEvent::Msg(Command::Copy(calculation(
        expression,
        result,
        ResultKind::Number,
    )))
}

fn errors() -> Vec<String> {
    Fakes::current().take_messages(Level::Error)
}

#[test]
fn a_setting_is_read_where_it_is_used() {
    let mut gadget = started();
    Fakes::current().set_setting("history_enabled", "false");
    Fakes::current().set_setting("heuristic_enabled", "false");

    let _ = testing::update(&mut gadget, copy("2+2", "4"));

    assert_eq!(stats_facts(&gadget), counted("0"));
    assert!(testing::query(&gadget, "6*7").0.is_nothing());
}

#[test]
fn a_setting_of_the_wrong_type_reads_as_its_default() {
    let mut gadget = testing::start_with::<CalculatorGadget>(|fakes| {
        fakes.set_setting("history_enabled", "\"yes\"");
        fakes.set_setting("heuristic_enabled", "3");
    })
    .expect("starts");

    let _ = testing::update(&mut gadget, copy("2+2", "4"));

    assert_eq!(stats_facts(&gadget), counted("1"));
    assert!(!testing::query(&gadget, "6*7").0.is_nothing());
}

// ----- the inline view above the results -----------------

/// The inline view of the answer to `query`, as the host takes it.
fn inline_of(
    gadget: &testing::TestGadget<CalculatorGadget>,
    query: &str,
) -> ui::InlineTree<String> {
    let (response, _) = testing::query(gadget, query);
    assert!(response.rows().is_empty(), "the answer has no rows");
    testing::validate(&response)
        .expect("the host takes the answer")
        .inline
        .unwrap_or_else(|| panic!("{query:?} answers an inline view"))
}

#[test]
fn math_without_a_prefix_answers_with_its_value_over_the_expression() {
    let gadget = started();

    let inline = inline_of(&gadget, "2+2");

    assert_eq!(
        (inline.key.as_str(), inline.title.as_str()),
        ("result", "4")
    );
    assert_eq!(inline.score, 1_000);
    assert_eq!(inline.content, answer("4", "2+2", false));
}

#[test]
fn the_inline_view_copies_on_enter_and_cmd_c_and_opens_the_calculator_on_cmd_enter() {
    let gadget = started();

    let inline = inline_of(&gadget, "2+2");

    let copy = encoded(&Command::Copy(calculation("2+2", "4", ResultKind::Number)));
    assert_eq!(
        inline.actions,
        Actions::new()
            .primary("Copy to Clipboard", copy.clone())
            .copy(copy)
            .secondary(
                "Open in Calculator",
                encoded(&Command::OpenCalculator("2+2".into()))
            )
    );
}

#[test]
fn a_comparison_answers_true_or_false_in_the_accent_colour() {
    let gadget = started();

    let inline = inline_of(&gadget, "2<3");

    assert_eq!(inline.title.as_str(), "true");
    assert_eq!(inline.content, answer("true", "2<3", true));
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
    let gadget = testing::start_with::<CalculatorGadget>(|fakes| {
        fakes.set_setting("heuristic_enabled", "false");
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
        .and_then(|inline| inline.actions.primary.as_ref())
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
        .map(|row| {
            (
                row.text(0).map(str::to_owned),
                row.text(1).map(str::to_owned),
            )
        })
        .collect();
    assert_eq!(
        recorded,
        [(Some("2<3".to_owned()), Some("boolean".to_owned()))]
    );
}

#[test]
fn open_in_calculator_opens_the_view_on_the_expression() {
    let mut gadget = started();
    let (response, _) = testing::query(&gadget, "2+2");
    let open = response
        .inline
        .as_ref()
        .and_then(|inline| inline.actions.secondary.as_ref())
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

// ----- copying and the history ---------------------------

#[test]
fn copying_a_history_row_writes_the_clipboard_records_it_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, copy("2+2", "4"));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
    assert_eq!(history_titles(&gadget), ["2+2"]);
}

#[test]
fn copying_an_expression_again_updates_its_row_under_the_same_id() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("2<3", "1"));
    let db = sql_storage::connection();
    db.execute(
        "UPDATE calc_history SET computed_at = '2000-01-01T00:00:00.000Z'",
        &[],
    )
    .expect("ages the row");
    let row = || {
        let rows = db
            .query(
                "SELECT id, result, result_type, computed_at > '2001' FROM calc_history",
                &[],
            )
            .expect("the history reads");
        assert_eq!(rows.len(), 1, "one row per expression");
        (
            rows[0].text(0).expect("an id").to_owned(),
            rows[0].text(1).expect("a result").to_owned(),
            rows[0].text(2).expect("a type").to_owned(),
            rows[0].integer(3).expect("a comparison"),
        )
    };
    let (id, ..) = row();

    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::Copy(calculation(
            "2<3",
            "true",
            ResultKind::Boolean,
        ))),
    );

    assert_eq!(row(), (id, "true".to_owned(), "boolean".to_owned(), 1));
}

#[test]
fn with_history_off_a_copy_is_not_recorded_and_the_view_lists_nothing() {
    let mut gadget = testing::start_with::<CalculatorGadget>(|fakes| {
        fakes.set_setting("history_enabled", "false");
    })
    .expect("starts");
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
    assert!(history_titles(&gadget).is_empty());
    assert_eq!(stats_facts(&gadget), counted("0"));
}

#[test]
fn a_failing_clipboard_shows_the_error_and_records_nothing() {
    let mut gadget = started();
    Fakes::current().fail_clipboard(true);
    let cmd = testing::update(&mut gadget, copy("2+2", "4"));
    match cmd.effects().as_slice() {
        [Effect::Fail(text)] => {
            assert!(text.starts_with("Could not copy the result: "), "{text}")
        }
        other => panic!("expected the failure message, got {other:?}"),
    }
    assert!(errors().is_empty());
    assert!(history_titles(&gadget).is_empty());
}

// ----- the statistics on the settings page ---------------

/// The facts of the statistics item, as the settings page reads its tree.
fn stats_facts(gadget: &testing::TestGadget<CalculatorGadget>) -> Vec<(String, String)> {
    let reply = testing::stats(gadget, "stats").expect("the stats item answers");
    testing::facts_of(&reply.into_tree()).expect("the host takes the stats tree")
}

/// The statistics of a history of `count` entries.
fn counted(count: &str) -> Vec<(String, String)> {
    vec![("History entries".to_owned(), count.to_owned())]
}

#[test]
fn the_statistics_item_is_one_fact_counting_the_history_entries() {
    let mut gadget = started();
    assert_eq!(stats_facts(&gadget), counted("0"));
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    let _ = testing::update(&mut gadget, copy("6*7", "42"));
    assert_eq!(stats_facts(&gadget), counted("2"));
}

#[test]
fn the_statistics_tree_lays_the_count_out_as_a_row_of_facts() {
    let reply = testing::stats(&started(), "stats").expect("the stats item answers");
    let tree = Tree::from_wire(
        &reply.into_tree(),
        testing::Root::Stats,
        &testing::Caps::HOST,
    )
    .expect("the host takes the stats tree");
    assert_eq!(
        tree,
        ui::facts(ui::Facts {
            size: ui::STATS_TEXT_SIZE,
            ..ui::Facts::new(vec![ui::Fact {
                label: "History entries".into(),
                value: ui::FactValue::Text("0".into()),
            }])
        })
    );
}

#[test]
fn a_statistics_item_the_calculator_does_not_declare_is_an_error() {
    let gadget = started();
    assert_eq!(
        testing::stats(&gadget, "settings_nope").map(|_| ()),
        Err("the gadget has no statistics \"settings_nope\"".to_string())
    );
}

// ----- the settings page's action and the retention timer -------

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
    assert_eq!(stats_facts(&gadget), counted("0"));
}

#[test]
fn the_clear_action_works_while_the_history_is_switched_off() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("2+2", "4"));
    Fakes::current().set_setting("history_enabled", "false");
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "history_enabled".into(),
            value: json!(false),
        },
    );
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear-history".into()),
    );
    assert_eq!(stats_facts(&gadget), counted("0"));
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
        [Effect::Fail(text)] => assert!(
            text.starts_with("Could not clear the history: delete the entries: "),
            "{text}"
        ),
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
        [Effect::Fail(
            "Could not run the action: the gadget declares no action settings_nope".into()
        )]
    );
}

#[test]
fn the_gadget_subscribes_a_retention_timer_every_thirty_minutes() {
    let gadget = started();

    // A subscription equals another with the same key and period. What the
    // tick does follows in the tests below, which fire it by its key.
    assert_eq!(
        testing::subscriptions(&gadget),
        [Sub::every(
            "retention-cleanup",
            Duration::from_secs(30 * 60),
            Command::CleanUp
        )
        .soon_after_start()]
    );
}

/// Inserts `count` rows from the year 2000, each with `padding` bytes of
/// expression, so that deleting them frees whole pages of the file.
fn insert_expired_rows(count: u64, padding: usize) {
    let db = sql_storage::connection();
    for index in 0..count {
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
             VALUES (?, ?, '1', 'number', '2000-01-01T00:00:00.000Z', ?)",
            &[
                SqlValue::Text(format!("old{index}")),
                SqlValue::Text("x".repeat(padding)),
                SqlValue::Text(format!("hash{index}")),
            ],
        )
        .expect("inserts an expired row");
    }
}

/// The pages the database file holds that no table uses.
fn free_pages() -> i64 {
    let rows = sql_storage::connection()
        .query("PRAGMA freelist_count", &[])
        .expect("reads the free page count");
    rows[0].integer(0).expect("a page count")
}

#[test]
fn a_cleanup_that_deletes_many_rows_vacuums_the_database() {
    let mut gadget = started();
    insert_expired_rows(VACUUM_AFTER_DELETED_ROWS, 600);

    let _ = testing::tick(&mut gadget, "retention-cleanup");

    assert_eq!(
        free_pages(),
        0,
        "the file was rebuilt without its free pages"
    );
}

#[test]
fn a_cleanup_that_deletes_few_rows_leaves_the_file_alone() {
    let mut gadget = started();
    insert_expired_rows(VACUUM_AFTER_DELETED_ROWS - 1, 600);

    let _ = testing::tick(&mut gadget, "retention-cleanup");

    assert!(free_pages() > 0, "deleted pages stay free for reuse");
}

#[test]
fn the_retention_tick_deletes_only_the_rows_older_than_the_setting() {
    let mut gadget = started();
    let db = sql_storage::connection();
    db.execute(
        "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
             VALUES ('old', 'old', '1', 'number', '2000-01-01T00:00:00.000Z', 'h1')",
        &[],
    )
    .expect("inserts the old row");
    let _ = testing::update(&mut gadget, copy("fresh", "2"));

    let cmd = testing::tick(&mut gadget, "retention-cleanup");

    assert!(cmd.effects().is_empty());
    assert_eq!(history_titles(&gadget), ["fresh"]);
}

#[test]
fn the_retention_setting_decides_which_rows_the_tick_deletes() {
    let mut gadget = started();
    sql_storage::connection()
        .execute(
            "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
                 VALUES ('ten', 'ten', '1', 'number', \
                         strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-10 days'), 'h1')",
            &[],
        )
        .expect("inserts a row ten days old");

    // Without a setting and with one that is no number of days, the
    // default of 30 days holds.
    let _ = testing::tick(&mut gadget, "retention-cleanup");
    assert_eq!(history_titles(&gadget), ["ten"]);
    Fakes::current().set_setting("retention_days", "-3");
    let _ = testing::tick(&mut gadget, "retention-cleanup");
    assert_eq!(history_titles(&gadget), ["ten"]);

    Fakes::current().set_setting("retention_days", "7");
    let _ = testing::tick(&mut gadget, "retention-cleanup");
    assert!(history_titles(&gadget).is_empty());
}

#[test]
fn a_cleanup_records_how_many_entries_it_deleted() {
    let mut gadget = started();
    insert_expired_rows(2, 1);
    Fakes::current().take_logs();

    let _ = testing::tick(&mut gadget, "retention-cleanup");
    let _ = testing::tick(&mut gadget, "retention-cleanup");

    let records: Vec<_> = Fakes::current()
        .take_logs()
        .into_iter()
        .map(|log| (log.level, log.message, log.fields))
        .collect();
    assert_eq!(
        records,
        [(
            Level::Debug,
            "Deleted 2 entries older than 30 days".to_owned(),
            vec![field("entries", &2_u64), field("days", &30_u32)]
        )]
    );
}

#[test]
fn a_retention_tick_that_cannot_run_reports_an_error() {
    let mut gadget = started();
    sql_storage::connection()
        .execute("DROP TABLE calc_history", &[])
        .expect("drops");

    let _ = testing::tick(&mut gadget, "retention-cleanup");

    let reported = errors();
    assert!(
        reported
            .iter()
            .any(|m| m.contains("delete the expired entries")),
        "{reported:?}"
    );
}

// ----- the evaluator and the heuristic -------------------

#[test]
fn a_stored_kind_reads_back_and_anything_else_reads_as_a_number() {
    for kind in [ResultKind::Number, ResultKind::Boolean] {
        assert_eq!(ResultKind::from_stored(kind.stored()), kind);
    }
    assert_eq!(ResultKind::Boolean.stored(), "boolean");
    assert_eq!(ResultKind::Number.stored(), "number");
    assert_eq!(ResultKind::from_stored(""), ResultKind::Number);
    assert_eq!(ResultKind::from_stored("Boolean"), ResultKind::Number);
}

#[test]
fn basic_arithmetic() {
    let r = evaluate("2 + 3").unwrap();
    assert_eq!(r.result, "5");
    assert_eq!(r.kind, ResultKind::Number);
}

// The pinned evalexpr release parses hex literals but not binary or
// octal ones. These tests pin that set, so a dependency change that
// alters it fails here.
#[test]
fn hex_literals_evaluate() {
    let r = evaluate("0xff + 1").unwrap();
    assert_eq!(r.result, "256");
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
    assert_eq!(r.result, "0.5");
}

#[test]
fn integer_display() {
    let r = evaluate("2^3").unwrap();
    assert_eq!(r.result, "8");
}

#[test]
fn boolean_comparison() {
    let r = evaluate("4 > 2").unwrap();
    assert_eq!(r.result, "true");
    assert_eq!(r.kind, ResultKind::Boolean);
}

#[test]
fn intra_expression_variables() {
    let r = evaluate("a = 5; a + 1").unwrap();
    assert_eq!(r.result, "6");
}

#[test]
fn math_function() {
    let r = evaluate("sqrt(144)").unwrap();
    assert_eq!(r.result, "12");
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
fn scientific_notation_keeps_the_whole_exponent() {
    for (value, shown) in [
        (1e20, "1e20"),
        (-1e20, "-1e20"),
        (1.5e100, "1.5e100"),
        (1e-10, "1e-10"),
        (2.25e-20, "2.25e-20"),
        (1.234_567_8e18, "1.234568e18"),
    ] {
        assert_eq!(format_float(value), shown);
    }
}

#[test]
fn scientific_notation_large() {
    let r = evaluate("10^16").unwrap();
    assert!(
        r.result.contains('e'),
        "expected scientific notation: {}",
        r.result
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
fn the_heuristic_knows_every_function_the_evaluator_takes() {
    let two_arguments = ["atan2", "log", "pow", "hypot", "min", "max"];
    let missed: Vec<String> = MATH_PREFIX_FUNCTIONS
        .iter()
        .chain(PLAIN_FUNCTIONS)
        .map(|name| {
            if two_arguments.contains(name) {
                format!("{name}(3,4)")
            } else {
                format!("{name}(1)")
            }
        })
        .filter(|query| evaluate(query).is_err() || try_extract_math(query).is_none())
        .collect();
    assert_eq!(missed, Vec::<String>::new());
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

// ----- the calculator view --------------------------------

fn calc_view(
    gadget: &testing::TestGadget<CalculatorGadget>,
    query: &str,
) -> testing::TestSession<CalcView> {
    testing::open::<CalcView>(gadget, OpenRequest::new(query)).expect("the view opens")
}

/// The time every row of [`seed_rows`] was copied at.
const SEEDED_AT: i64 = 1_704_067_200;

/// Writes history rows keyed `id0000` and on, each `(expression, result)`
/// a second after the one before, so the last is the newest.
fn seed_rows(rows: &[(&str, &str)]) {
    seed_rows_of_kind(rows, "number");
}

fn seed_rows_of_kind(rows: &[(&str, &str)], kind: &str) {
    let db = sql_storage::connection();
    for (index, (expression, result)) in rows.iter().enumerate() {
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
                 VALUES (?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', '2024-01-01', ?), ?)",
            &[
                SqlValue::Text(format!("id{index:04}")),
                SqlValue::Text((*expression).to_owned()),
                SqlValue::Text((*result).to_owned()),
                SqlValue::Text(kind.to_owned()),
                SqlValue::Text(format!("+{index} seconds")),
                SqlValue::Text(format!("hash{index}")),
            ],
        )
        .expect("a history row inserts");
    }
}

/// Writes `count` history rows `0+0`, `1+0` and on, the newest last.
fn seed_history(count: usize) {
    seed_history_of_kind(count, "number");
}

fn seed_history_of_kind(count: usize, kind: &str) {
    let rows: Vec<(String, String)> = (0..count)
        .map(|index| (format!("{index}+0"), index.to_string()))
        .collect();
    let rows: Vec<(&str, &str)> = rows
        .iter()
        .map(|(expression, result)| (expression.as_str(), result.as_str()))
        .collect();
    seed_rows_of_kind(&rows, kind);
}

#[test]
fn the_calculator_has_no_search_prefix_and_its_view_takes_equals() {
    assert!(<CalculatorGadget as Gadget>::PREFIXES.is_empty());
    let views = <CalculatorGadget as torchsnap_gadget_sdk::GadgetViews>::views();
    let prefixes: Vec<(&str, Option<&str>)> = views
        .iter()
        .map(|view| (view.name.as_str(), view.prefix.as_deref()))
        .collect();
    assert_eq!(prefixes, [("calc", Some("=")), ("entry", None)]);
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

#[test]
fn a_bare_equals_shows_the_hint_above_the_history() {
    let gadget = started();
    seed_rows(&[("2+2", "4"), ("12*7", "84")]);

    let session = calc_view(&gadget, "");

    let parts = parts(session.tree());
    assert_eq!(parts.len(), 2, "the hint over the list: {parts:?}");
    assert_eq!(parts[0], hint());
    assert_eq!(
        list_of(session.tree())
            .expect("the history list")
            .rows
            .built(),
        [
            history_entry("id0001", "12*7", "84", SEEDED_AT + 1, vec![], vec![]),
            history_entry("id0000", "2+2", "4", SEEDED_AT, vec![], vec![]),
        ],
        "the whole history, newest first"
    );
}

#[test]
fn the_view_fills_the_launcher_so_the_list_takes_the_room_below_the_hint() {
    let gadget = started();
    let session = calc_view(&gadget, "");
    let ui::Primitive::Div(root) = session.tree() else {
        panic!("the view's root is a column");
    };
    assert_eq!(root.sizing.grow, 1.0);
    assert_eq!(root.sizing.min.height, ui::Size::Points(0.0));
}

#[test]
fn typing_an_expression_shows_its_result_as_the_first_row_of_the_list() {
    let gadget = started();
    seed_rows(&[("6*7", "42")]);
    let mut session = calc_view(&gadget, "");

    let _ = session.query("6*7");

    assert_eq!(parts(session.tree()).len(), 1, "no hint above the list");
    let rows = list_of(session.tree()).expect("the list").rows.built();
    assert_eq!(rows[0], result_entry("42", "6*7"));
    assert_eq!(session.item_keys(), ["result", "id0000"]);
    assert_eq!(
        session.outline()[0],
        "option \"42\" 1 of 2",
        "the first stop, which takes the search field's Return"
    );
}

#[test]
fn copying_the_result_from_the_view_dismisses_and_records_the_history() {
    let gadget = started();
    let mut session = calc_view(&gadget, "6*7");

    let cmd = session.run_slot("result", Slot::Primary);

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("42"));
    session.close();
    assert_eq!(history_titles(&gadget), ["6*7"]);
}

#[test]
fn an_expression_that_does_not_evaluate_shows_why_above_the_list_and_is_no_stop() {
    let gadget = started();
    let session = calc_view(&gadget, "2+");

    let message = evaluate("2+").expect_err("2+ does not evaluate");
    let parts = parts(session.tree());
    assert_eq!(parts[0], error_notice(&message, "2+"));
    assert!(session.stop_keys().is_empty(), "{:?}", session.stop_keys());
}

#[test]
fn typing_narrows_the_history_to_the_rows_that_match_and_marks_the_match() {
    let gadget = started();
    seed_rows(&[("sqrt(144)", "12"), ("2+2", "4"), ("12*7", "84")]);

    let session = calc_view(&gadget, "s");

    assert_eq!(
        list_of(session.tree()).expect("the list").rows.built(),
        [history_entry(
            "id0000",
            "sqrt(144)",
            "12",
            SEEDED_AT,
            vec![0],
            vec![]
        )]
    );
}

#[test]
fn a_result_matches_too_and_is_marked_in_the_subtitle() {
    let gadget = started();
    seed_rows(&[("12*7", "84"), ("2+2", "4")]);
    let mut session = calc_view(&gadget, "");

    let _ = session.query("84");

    let rows = list_of(session.tree()).expect("the list").rows.built();
    assert_eq!(rows[0], result_entry("84", "84"), "84 is a value too");
    assert_eq!(
        rows[1..],
        [history_entry(
            "id0000",
            "12*7",
            "84",
            SEEDED_AT,
            vec![],
            vec![0, 1]
        )]
    );
}

#[test]
fn a_query_found_in_expression_and_result_marks_both() {
    let gadget = started();
    seed_rows(&[("6*4", "24")]);

    let session = calc_view(&gadget, "4");

    let rows = list_of(session.tree()).expect("the list").rows.built();
    assert_eq!(
        rows.last(),
        Some(&history_entry(
            "id0000",
            "6*4",
            "24",
            SEEDED_AT,
            vec![2],
            vec![1]
        ))
    );
}

#[test]
fn words_spread_over_expression_and_result_keep_the_row_and_mark_neither() {
    let gadget = started();
    seed_rows(&[("12*7", "84"), ("2+2", "4")]);

    let session = calc_view(&gadget, "12 84");

    assert_eq!(
        list_of(session.tree()).expect("the list").rows.built(),
        [history_entry(
            "id0000",
            "12*7",
            "84",
            SEEDED_AT,
            vec![],
            vec![]
        )]
    );
}

#[test]
fn the_best_match_comes_first() {
    let gadget = started();
    // The newest row matches `12` only scattered, the oldest at its start.
    seed_rows(&[("12+1", "13"), ("1*2", "2")]);

    let session = calc_view(&gadget, "12");

    assert_eq!(session.item_keys(), ["result", "id0000", "id0001"]);
}

#[test]
fn a_query_that_matches_no_row_says_so_below_the_error() {
    let gadget = started();
    seed_rows(&[("2+2", "4")]);

    let session = calc_view(&gadget, "zz");

    let parts = parts(session.tree());
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert_eq!(parts[1], empty("No matches found", None));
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
}

#[test]
fn the_whole_history_is_listed_newest_first() {
    let gadget = started();
    seed_history(150);
    let session = calc_view(&gadget, "");
    let collection = session.collection("history").expect("the history list");
    assert_eq!(collection.total, 150);
    assert_eq!(session.item_keys()[0], "id0149", "the newest first");
}

/// Rows of [`seed_history_past_the_result_cap`].
const PAST_THE_RESULT_CAP: u32 = 5_000;

/// More history than one SQL result may hold: the fake's cap is lowered to
/// 1 MiB, and these rows take about 2 MB. The length is in the stored kind,
/// which counts in the result and reaches neither the list nor the search.
/// One page of the history, 2,000 rows, stays below the cap.
fn seed_history_past_the_result_cap() {
    Fakes::current().limit_sql_results(1 << 20);
    seed_history_of_kind(PAST_THE_RESULT_CAP as usize, &"n".repeat(100));
}

#[test]
fn a_history_past_the_size_of_one_sql_result_loads_with_its_newest_rows_first() {
    let gadget = started();
    seed_history_past_the_result_cap();
    assert!(
        sql_storage::connection()
            .query(&format!("SELECT {HISTORY_COLUMNS} FROM calc_history"), &[])
            .is_err(),
        "the rows no longer fit one result, or this test proves nothing"
    );

    let mut session = calc_view(&gadget, "");

    let history = session.collection("history").expect("the history list");
    assert_eq!(history.total, PAST_THE_RESULT_CAP);
    assert_eq!(session.item_keys()[0], "id4999", "the newest first");
    let _ = session.scroll_to("history", PAST_THE_RESULT_CAP - 50, 50);
    assert_eq!(
        session.item_keys().last().map(String::as_str),
        Some("id0000"),
        "the oldest row last"
    );
}

#[test]
fn a_history_past_the_size_of_one_sql_result_is_searched_to_its_oldest_row() {
    let gadget = started();
    seed_history_past_the_result_cap();

    // `0+0` is the oldest row and the only one with its expression.
    let session = calc_view(&gadget, "0+0");
    let keys = session.item_keys();
    assert!(
        keys.iter().any(|key| key == "id0000"),
        "the oldest row matches: {keys:?}"
    );
}

/// The ids of `rows`, in order.
fn ids(rows: &[HistoryRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn the_history_read_in_pages_is_the_whole_history_newest_first_for_any_page_size() {
    let _gadget = started();
    seed_history(20);
    let newest_first: Vec<String> = (0..20).rev().map(|index| format!("id{index:04}")).collect();

    for page_size in [1, 7, 10, 19, 20, 21, 500] {
        let rows = read_history(&sql_storage::connection(), page_size).expect("the history reads");
        assert_eq!(ids(&rows), newest_first, "pages of {page_size}");
    }
}

#[test]
fn rows_copied_in_the_same_instant_each_come_once_across_the_pages() {
    let _gadget = started();
    let db = sql_storage::connection();
    for index in 0..12 {
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
                 VALUES (?, ?, '1', 'number', '2024-01-01T00:00:00.000Z', ?)",
            &[
                SqlValue::Text(format!("id{index:04}")),
                SqlValue::Text(format!("{index}+0")),
                SqlValue::Text(format!("hash{index}")),
            ],
        )
        .expect("a history row inserts");
    }

    let rows = read_history(&db, 5).expect("the history reads");

    let mut seen = ids(&rows);
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen.len(),
        12,
        "a row repeated or went missing across pages"
    );
}

#[test]
fn an_empty_history_reads_as_no_rows() {
    let _gadget = started();
    let rows = read_history(&sql_storage::connection(), 5).expect("the history reads");
    assert!(rows.is_empty());
}

#[test]
fn a_history_longer_than_one_excerpt_is_listed_to_its_oldest_row() {
    let gadget = started();
    seed_history(600);
    let mut session = calc_view(&gadget, "");
    let history = session.collection("history").expect("the history list");
    assert_eq!(history.total, 600);
    let _ = session.scroll_to("history", 550, 50);
    assert_eq!(
        session.item_keys().last().map(String::as_str),
        Some("id0000"),
        "the oldest row last"
    );
}

#[test]
fn the_list_s_source_puts_the_result_before_the_matching_history() {
    // Every row matches the query equally, so the history keeps its order
    // behind the result.
    let history: Vec<HistoryRow> = (0..600)
        .map(|index| HistoryRow {
            id: format!("id{index:04}"),
            calculation: calculation("2+2", "4", ResultKind::Number),
            computed_at_unix_seconds: SEEDED_AT,
        })
        .collect();
    let view = CalcView {
        query: "2+2".into(),
        outcome: Some(evaluate("2+2")),
        history: history.into_iter().map(ShownRow::of).collect(),
        history_enabled: true,
    };
    let tree = view.view();
    let mut lists = Vec::new();
    fn find<'t>(
        tree: &'t ui::Primitive<CalcMsg>,
        lists: &mut Vec<&'t ui::RowSource<ui::Primitive<CalcMsg>>>,
    ) {
        match tree {
            ui::Primitive::VirtualList(list) => lists.push(&list.rows),
            ui::Primitive::Div(div) => div.children.iter().for_each(|child| find(child, lists)),
            _ => {}
        }
    }
    find(&tree, &mut lists);
    let rows = lists[0];
    assert!(rows.is_source(), "the view builds no row itself");
    assert_eq!(rows.len(), 601, "the result and every history row");

    let keys = |range: std::ops::Range<usize>| -> Vec<String> {
        rows.clone()
            .into_range(range)
            .iter()
            .filter_map(|row| ui::path::key_of(row).map(str::to_owned))
            .collect()
    };
    assert_eq!(keys(0..3), [RESULT_KEY, "id0000", "id0001"]);
    assert_eq!(keys(599..601), ["id0598", "id0599"]);
}

#[test]
fn a_stored_boolean_copies_as_a_boolean() {
    let mut gadget = started();
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::Copy(calculation(
            "2<3",
            "true",
            ResultKind::Boolean,
        ))),
    );
    let mut session = calc_view(&gadget, "");
    let key = session.item_keys()[0].to_owned();

    let _ = session.run_slot(&key, Slot::Copy);

    let rows = sql_storage::connection()
        .query("SELECT result_type FROM calc_history", &[])
        .expect("the history reads");
    assert_eq!(rows[0].text(0), Some("boolean"));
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
    let _ = testing::tick(&mut gadget, "retention-cleanup");
    assert_eq!(Fakes::current().notified().len(), 1);
}

#[test]
fn switching_the_history_off_empties_an_open_view() {
    let mut gadget = started();
    let _ = testing::update(&mut gadget, copy("1+1", "2"));
    let mut session = calc_view(&gadget, "");
    assert_eq!(session.item_keys().len(), 1);
    assert_eq!(session.subscriptions(), [Sub::setting("history_enabled")]);

    Fakes::current().set_setting("history_enabled", "false");
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "history_enabled".into(),
            value: json!(false),
        },
    );
    let _ = session.setting("history_enabled", json!(false));

    assert!(session.item_keys().is_empty());
}

#[test]
fn an_empty_history_says_where_copied_results_go() {
    let gadget = started();
    let session = calc_view(&gadget, "");
    assert_eq!(
        parts(session.tree()),
        [
            hint(),
            empty("No calculations yet", Some("Copied results show up here"))
        ]
    );
}

#[test]
fn with_history_off_the_empty_list_says_so_and_where_to_turn_it_on() {
    let gadget = testing::start_with::<CalculatorGadget>(|fakes| {
        fakes.set_setting("history_enabled", "false");
    })
    .expect("starts");
    let session = calc_view(&gadget, "");
    assert_eq!(
        parts(session.tree())[1],
        empty(
            "History is off",
            Some("Turn it on in the calculator's settings to keep copied results.")
        )
    );
}

#[test]
fn switching_the_history_off_in_an_open_view_changes_its_empty_state() {
    let mut gadget = started();
    let mut session = calc_view(&gadget, "");
    Fakes::current().set_setting("history_enabled", "false");
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "history_enabled".into(),
            value: json!(false),
        },
    );
    let _ = session.setting("history_enabled", json!(false));

    assert!(holds(
        session.tree(),
        &empty(
            "History is off",
            Some("Turn it on in the calculator's settings to keep copied results.")
        )
    ));
}

// ----- the entry view --------------------------------------

/// The entry view of the one row a copy of `expression` wrote.
fn entry_of(
    gadget: &mut testing::TestGadget<CalculatorGadget>,
    expression: &str,
    result: &str,
) -> (String, testing::TestSession<EntryView>) {
    let _ = testing::update(gadget, copy(expression, result));
    let key = calc_view(gadget, "").item_keys()[0].to_owned();
    let entry = testing::open::<EntryView>(gadget, OpenRequest::new("").with_argument(key.clone()))
        .expect("the entry view opens");
    (key, entry)
}

#[test]
fn the_entry_view_shows_the_result_as_the_inline_view_does_in_one_stop() {
    let mut gadget = started();
    let (key, entry) = entry_of(&mut gadget, "1+1", "2");

    let result = ui::Primitive::from(ActionableProps {
        key: "result".into(),
        label: "2".into(),
        actions: copying(&copy_message("1+1", "2")).delete(Action::labeled(
            "Remove from History",
            encoded(&CalcMsg::Remove(key)),
        )),
        disabled: false,
        query_preview: None,
        child: ui::card(answer("2", "1+1", false)),
    });
    // A lone actionable never takes the search field's Return; the
    // tabgroup around it does.
    let stop = ui::Primitive::from(TabgroupProps {
        key: "entry".into(),
        active: true,
        initial: None,
        child: result,
    });
    assert!(holds(entry.tree(), &stop), "{:?}", entry.tree());
}

#[test]
fn the_entry_view_lists_the_expression_its_kind_and_when_it_was_copied() {
    let mut gadget = started();
    let (key, entry) = entry_of(&mut gadget, "1+1", "2");
    let copied_at = load_history_row(&sql_storage::connection(), &key)
        .expect("the row reads")
        .expect("the row is there")
        .computed_at_unix_seconds;

    let facts = ui::facts(ui::Facts::new(vec![
        ui::Fact {
            label: "Expression".into(),
            value: ui::FactValue::Text("1+1".into()),
        },
        ui::Fact {
            label: "Type".into(),
            value: ui::FactValue::Text("Number".into()),
        },
        ui::Fact {
            label: "Calculated".into(),
            value: ui::FactValue::Time {
                unix_seconds: copied_at,
            },
        },
    ]));
    assert!(holds(entry.tree(), &facts), "{:?}", entry.tree());
}

#[test]
fn a_boolean_entry_shows_its_value_in_the_accent_colour() {
    let mut gadget = started();
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::Copy(calculation(
            "2<3",
            "true",
            ResultKind::Boolean,
        ))),
    );
    let key = calc_view(&gadget, "").item_keys()[0].to_owned();
    let entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key))
        .expect("the entry view opens");

    assert!(holds(entry.tree(), &ui::card(answer("true", "2<3", true))));
    assert!(entry.texts().contains(&"Boolean".to_owned()));
}

#[test]
fn copying_a_result_from_the_entry_view_dismisses_the_launcher() {
    let mut gadget = started();
    let (_, mut entry) = entry_of(&mut gadget, "1+1", "2");

    let cmd = entry.run_slot("result", Slot::Copy);

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("2"));
}

#[test]
fn removing_an_entry_closes_the_entry_view() {
    let mut gadget = started();
    let (_, mut entry) = entry_of(&mut gadget, "1+1", "2");

    let cmd = entry.run_slot("result", Slot::Delete);

    assert_eq!(cmd.effects(), [Effect::CloseView]);
    assert!(history_titles(&gadget).is_empty());
}

#[test]
fn an_entry_deleted_meanwhile_says_so() {
    let gadget = started();
    let entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument("gone"))
        .expect("the entry view opens");
    assert_eq!(
        *entry.tree(),
        empty("This calculation is no longer in the history", None)
    );
}
