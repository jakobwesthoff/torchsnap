// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::logging::Level;
use torchsnap_gadget_sdk::testing::{self, Fakes, Opened};

fn started() -> testing::TestGadget<TemplatePlugin> {
    testing::start::<TemplatePlugin>().expect("the template starts")
}

fn records_at(level: Level) -> Vec<String> {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| record.level as u8 == level as u8)
        .map(|record| record.message)
        .collect()
}

/// The count the settings page shows under Statistics, asked as the
/// page asks it.
fn counted_rows(gadget: &testing::TestGadget<TemplatePlugin>) -> String {
    let reply = testing::stats(gadget, "stats").expect("the stats item answers");
    let value = serde_json::Value::from(reply);
    assert_eq!(value["rows"][0]["label"], "Rows in enable_log");
    value["rows"][0]["value"]
        .as_str()
        .expect("a text value")
        .to_owned()
}

#[test]
fn the_statistics_item_counts_the_log_rows() {
    let mut gadget = started();
    assert_eq!(counted_rows(&gadget), "1");
    let _ = testing::tick(&mut gadget, "heartbeat");
    assert_eq!(counted_rows(&gadget), "2");
}

#[test]
fn a_statistics_item_the_template_does_not_declare_is_an_error() {
    let gadget = started();
    assert_eq!(
        testing::stats(&gadget, "settings_nope").map(|_| ()),
        Err("gadget has no statistics: settings_nope".to_string())
    );
}

#[test]
fn a_settings_action_the_template_does_not_declare_says_so() {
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
fn starting_records_one_row_in_the_log_table() {
    let gadget = started();
    assert_eq!(counted_rows(&gadget), "1");
}

#[test]
fn the_gadget_subscribes_a_heartbeat_and_a_log_trim() {
    let gadget = started();

    // A subscription equals another with the same key, period and
    // placement. What the tick does follows in the tests below, which fire
    // it by its key.
    assert_eq!(
        testing::subscriptions(&gadget),
        Sub::batch([
            Sub::every("heartbeat", Duration::from_secs(5 * 60), Command::Heartbeat),
            Sub::every("trim-log", Duration::from_secs(30 * 60), Command::TrimLog)
                .soon_after_start(),
        ])
    );
}

fn add_log_rows(count: usize) {
    let db = sql_storage::connection();
    for _ in 0..count {
        db.execute("INSERT INTO enable_log DEFAULT VALUES", &[])
            .expect("inserts a row");
    }
}

#[test]
fn the_log_trim_keeps_the_newest_rows_and_drops_the_older_ones() {
    let mut gadget = started();
    add_log_rows(LOG_ROWS_KEPT + 49);

    let cmd = testing::tick(&mut gadget, "trim-log");

    assert!(cmd.effects().is_empty());
    assert_eq!(counted_rows(&gadget), LOG_ROWS_KEPT.to_string());
    let oldest = sql_storage::query_one(
        &sql_storage::connection(),
        "SELECT MIN(id) FROM enable_log",
        &[],
    )
    .expect("reads the oldest id")
    .and_then(|row| row.integer(0))
    .expect("an id");
    assert_eq!(oldest, 51, "the 50 oldest of the 150 rows are gone");
}

#[test]
fn the_log_trim_leaves_a_short_log_alone() {
    let mut gadget = started();
    add_log_rows(3);

    let _ = testing::tick(&mut gadget, "trim-log");

    assert_eq!(counted_rows(&gadget), "4");
}

#[test]
fn a_log_trim_that_cannot_run_reports_an_error_and_does_not_panic() {
    let mut gadget = started();
    sql_storage::connection()
        .execute("DROP TABLE enable_log", &[])
        .expect("drops");

    let _ = testing::tick(&mut gadget, "trim-log");

    let errors = records_at(Level::Error);
    assert!(errors.iter().any(|m| m.contains("Log trim")), "{errors:?}");
}

#[test]
fn the_heartbeat_timer_records_another_row() {
    let mut gadget = started();
    let cmd = testing::tick(&mut gadget, "heartbeat");
    assert!(cmd.effects().is_empty());
    assert_eq!(counted_rows(&gadget), "2");
}

#[test]
fn a_heartbeat_that_cannot_write_reports_an_error_and_does_not_panic() {
    let mut gadget = started();
    sql_storage::connection()
        .execute("DROP TABLE enable_log", &[])
        .expect("drops");
    let _ = testing::tick(&mut gadget, "heartbeat");
    let errors = records_at(Level::Error);
    assert!(errors.iter().any(|m| m.contains("Heartbeat")), "{errors:?}");
}

#[test]
fn a_setting_change_is_logged_with_its_key() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "greeting".into(),
            value: serde_json::json!("Hi"),
        },
    );
    assert!(cmd.effects().is_empty());
    let infos = records_at(Level::Info);
    assert!(
        infos.iter().any(|m| m.contains("`greeting` changed")),
        "{infos:?}"
    );
}

#[test]
fn the_demo_catalog_entry_runs_and_dismisses() {
    let mut gadget = started();
    let entries = testing::catalog(&gadget);
    assert_eq!(entries[0].key(), "template-demo");
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Demo));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}

#[test]
fn opening_a_url_asks_the_opener_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://example.com".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [Opened::Url("https://example.com".into())]
    );
}

#[test]
fn opening_a_plain_http_url_is_refused_like_on_the_host() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("http://example.com".into())),
    );
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => {
            assert!(text.contains("scheme not permitted: http"), "{text}");
        }
        other => panic!("expected the refusal, got {other:?}"),
    }
    assert!(Fakes::current().opened().is_empty());
}

#[test]
fn a_failing_opener_shows_the_error_and_writes_no_record_of_its_own() {
    let mut gadget = started();
    Fakes::current().fail_opener(true);
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://example.com".into())),
    );
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => assert!(text.starts_with("open URL: "), "{text}"),
        other => panic!("expected the failure message, got {other:?}"),
    }
    assert!(records_at(Level::Error).is_empty());
}

#[test]
fn behind_the_prefix_the_query_comes_back_as_one_row() {
    let gadget = started();
    let (response, _) = testing::query_with_prefix(&gadget, "tpl:", "hello");
    assert_eq!(response.rows().len(), 1);
    assert_eq!(response.rows()[0].item.title_text(), "hello");
}

#[test]
fn without_the_prefix_or_without_a_query_the_gadget_takes_no_part() {
    let gadget = started();
    assert!(testing::query(&gadget, "hello").0.is_nothing());
    assert!(
        testing::query_with_prefix(&gadget, "tpl:", "")
            .0
            .is_nothing()
    );
}

#[test]
fn the_prefix_shows_the_query_as_a_row() {
    let entry = echo_entry("hello");
    assert_eq!(entry.score, 1000);
    assert_eq!(entry.item.key(), "template-echo");
    assert_eq!(entry.item.title_text(), "hello");
    assert_eq!(
        entry.item.actions().primary,
        Some(Action::labeled("Run demo", Command::Demo))
    );
}

// ----- the settle task -----------------------------------

use std::time::Duration;
use torchsnap_gadget_sdk::testing::RequestKind;

fn row_titles(gadget: &testing::TestGadget<TemplatePlugin>, query: &str) -> Vec<String> {
    testing::query_with_prefix(gadget, "tpl:", query)
        .0
        .rows()
        .iter()
        .map(|row| row.item.title_text().to_owned())
        .collect()
}

#[test]
fn a_search_behind_the_prefix_starts_one_timer_and_shows_the_settled_row_after_it() {
    let mut gadget = started();

    assert_eq!(row_titles(&gadget, "hello"), ["hello"]);
    let waiting = testing::pending();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].kind, RequestKind::Sleep);
    assert_eq!(waiting[0].target, "300 ms");

    let early = testing::elapse(&mut gadget, Duration::from_millis(299));
    assert!(early.effects().is_empty());
    let settled = testing::elapse(&mut gadget, Duration::from_millis(1));

    assert_eq!(settled.effects(), [Effect::RerunQuery]);
    assert_eq!(
        row_titles(&gadget, "hello"),
        ["hello", "Settled on \"hello\""]
    );
    assert!(
        testing::pending().is_empty(),
        "a settled query waits for nothing"
    );
}

#[test]
fn typing_on_replaces_the_timer_so_only_the_last_query_settles() {
    let mut gadget = started();
    let _ = row_titles(&gadget, "hel");
    let first = testing::pending()[0].id;
    let _ = row_titles(&gadget, "hello");

    assert_eq!(Fakes::current().cancelled_requests(), [first]);
    assert_eq!(testing::pending().len(), 1);
    let _ = testing::elapse(&mut gadget, Duration::from_millis(300));
    assert_eq!(
        row_titles(&gadget, "hello"),
        ["hello", "Settled on \"hello\""]
    );
}

#[test]
fn a_settled_row_of_an_older_query_is_not_shown_for_a_newer_one() {
    let mut gadget = started();
    let _ = row_titles(&gadget, "hello");
    let _ = testing::elapse(&mut gadget, Duration::from_millis(300));

    assert_eq!(row_titles(&gadget, "hello!"), ["hello!"]);
    assert_eq!(
        testing::pending().len(),
        1,
        "the new query settles on its own"
    );
}

#[test]
fn a_search_without_the_prefix_or_without_a_query_starts_no_timer() {
    let gadget = started();
    let _ = testing::query(&gadget, "hello");
    let _ = row_titles(&gadget, "");
    assert!(testing::pending().is_empty());
}

#[test]
fn a_settle_message_survives_the_json_the_host_carries_it_in() {
    let message = Command::Settled("hello".into());
    let text = serde_json::to_string(&message).expect("encodes");
    let back: Command = serde_json::from_str(&text).expect("decodes");
    assert_eq!(back, message);
}

// =========================================================
// The view on the settings page
// =========================================================

fn settings_tools(gadget: &testing::TestGadget<TemplatePlugin>) -> testing::TestSession<ToolsView> {
    let request = OpenRequest::new("").with_surface(Surface::Settings);
    testing::open::<ToolsView>(gadget, request).expect("the page's view opens")
}

#[test]
fn the_page_s_view_adds_a_row_the_statistics_count() {
    let gadget = started();
    let mut tools = settings_tools(&gadget);
    assert_eq!(counted_rows(&gadget), "1");
    let _ = tools.run_slot("add-row", Slot::Primary);
    assert_eq!(counted_rows(&gadget), "2");
}

#[test]
fn the_greeting_button_shows_a_message_and_changes_its_caption() {
    let gadget = started();
    let mut tools = settings_tools(&gadget);
    let cmd = tools.run_slot("greet", Slot::Primary);
    assert!(cmd.effects().iter().any(
        |effect| matches!(effect, Effect::ShowMessage(text) if text == "Hello from the view")
    ));
}
