// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Template Gadget
//
// Starting point for new Torchsnap WASM gadgets. Showcases
// the full gadget authoring surface so you can copy this
// directory, rename the gadget ID in `manifest.toml` and
// `Cargo.toml`, and build from here.
//
// What this file demonstrates:
//
// - One `Gadget` impl on the type that holds the gadget's
//   state, wired with `define_gadget!`. `start` builds the value,
//   the SDK keeps it while the gadget is enabled and hands it to
//   every call, `stop` takes it back
// - Always-on entries via `catalog()`, which the SDK publishes to
//   the host whenever the list changes
// - Prefix-triggered results via `search()`
// - Actions in fixed slots, each carrying a message of the
//   gadget's own `Command` type, run via `update()`; the
//   returned `Cmd` says what the launcher does next
// - Structured logging with metadata
// - Reading gadget settings via the `settings::get` host
//   import and parsing the JSON-encoded values
// - Reacting to user setting changes via
//   `GadgetEvent::SettingChanged`
// - A settings page declared in `manifest.toml`
//   (`[[settings-page.section]]`, ADR 77) whose statistics
//   block the gadget answers in `Gadget::stats`, by the `id`
//   value of the manifest's `stats` item
// - Per-gadget SQLite storage via the `sql_storage::connection` host
//   import and a `[storage.sql]` block in `manifest.toml`
//   listing migration files. The host creates the database
//   and applies migrations before `start` runs
// - Scheduled background work via `[schedules.<id>]` tables in
//   `manifest.toml`, which reach `update()` as
//   `GadgetEvent::Scheduled`. The host runs a per-gadget tokio
//   scheduler that fires them at the cron-scheduled time
// - Tests on the host target with the SDK's `testing` feature:
//   see the `tests` module at the bottom; `just test-gadget
//   template` runs them
//
// - Work that takes time as a task: `Cmd::task` runs a future,
//   delivers its output to `update()` as a message and the
//   message asks the launcher to search again with
//   `Cmd::rerun_query()`. `search()` itself never waits. The
//   settle task below shows the pattern with `time::sleep`
// =========================================================

use std::time::Duration;

use torchsnap_gadget_sdk::prelude::*;

/// The gadget's state. Its data lives in the SQL table, except for the
/// query the settle task last finished for.
struct TemplatePlugin {
    /// The query the user stopped typing at, as the settle task reported
    /// it. `search` shows the settled row while the query on screen is
    /// this one.
    settled: Option<String>,
}

define_gadget!(TemplatePlugin);

// =========================================================
// The gadget
// =========================================================

impl Gadget for TemplatePlugin {
    type Msg = Command;
    const PREFIXES: &'static [&'static str] = &["tpl:"];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        // Read each setting once at startup so internal state
        // matches whatever the user configured (or whatever
        // `manifest.toml`'s `[settings]` defaults set). For
        // settings read frequently from a hot path, keep the
        // parsed value in a field of the gadget and refresh it
        // from `GadgetEvent::SettingChanged`; this example just logs
        // the values to keep the wiring visible.
        let greeting: String = settings::get_or_else("greeting", || "(unset)".into());
        let verbose: bool = settings::get_or("verbose", false);

        // Append a row recording this start. The host
        // initializes the database before `start` runs, so
        // sql_storage::connection() is always ready.
        {
            let db = sql_storage::connection();
            if let Err(e) = db.execute("INSERT INTO enable_log DEFAULT VALUES", &[]) {
                warn!("recording enable timestamp failed: {e}");
            }
        }

        // Typed fields sit next to the message in the console.
        info!(greeting = greeting, verbose = verbose; "Template gadget enabled");
        let plugin = TemplatePlugin { settled: None };
        Ok((plugin, Cmd::none()))
    }

    fn stop(self) {
        info!("Template gadget disabled");
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            // An action the user ran on one of the gadget's rows.
            // `Cmd::dismiss()` hides the launcher; a failed action
            // answers with `Cmd::show_message(text)`, which the
            // launcher shows as the action's error.
            GadgetEvent::Msg(Command::Demo) => {
                info!("Executed the demo entry");
                Cmd::dismiss()
            }
            GadgetEvent::Msg(Command::OpenUrl(url)) => match opener::open_url(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(e) => Cmd::show_message(format!("open URL: {e}")),
            },

            // The message of the settle task `search` started. The
            // model keeps the answer and the launcher searches again, so
            // the row appears without another keystroke.
            GadgetEvent::Msg(Command::Settled(query)) => {
                self.settled = Some(query);
                Cmd::rerun_query()
            }

            // The host coalesces rapid same-key writes (e.g. a
            // slider being dragged) before this fires, so it is
            // safe to react to every change; there is no need to
            // debounce on the gadget side. Push the parsed value
            // into a field here so later calls see the latest
            // state. This example just logs the change.
            GadgetEvent::SettingChanged { key, value } => {
                info!(key = key, value = value.to_string(); "Setting `{key}` changed");
                Cmd::none()
            }

            // Each `[schedules.<id>]` table in `manifest.toml` declares
            // a 5-field POSIX cron expression. The host delivers the
            // schedule's id when it is due. A
            // scheduled task is best-effort background work: it
            // cannot ask the launcher for anything, and a failure
            // belongs in the console, which does not disable the
            // gadget.
            GadgetEvent::Scheduled(task_id) => {
                match task_id.as_str() {
                    // The `heartbeat` task fires every 5 minutes per
                    // the manifest schedule. It records a row in the
                    // SQL table and logs the timestamp so gadget
                    // authors can see the scheduler firing in
                    // devtools.
                    "heartbeat" => {
                        let db = sql_storage::connection();
                        match db.execute("INSERT INTO enable_log DEFAULT VALUES", &[]) {
                            Ok(_) => info!("Heartbeat fired"),
                            Err(e) => error!("Heartbeat could not record its row: insert: {e}"),
                        }
                    }
                    other => error!("unknown task: {other}"),
                }
                Cmd::none()
            }

            // An `action` item of the settings page runs here, with the
            // item's `id` from `manifest.toml`. Return
            // `Cmd::none()` when it worked, or `Cmd::show_message(text)`
            // when it failed: the page shows the text as the item's
            // error. This manifest declares no `action` item, so every
            // id is unknown.
            GadgetEvent::SettingsAction(action) => {
                warn!("The settings page ran an action the template does not declare: {action}");
                Cmd::show_message(format!("unknown settings action: {action}"))
            }

            _ => Cmd::none(),
        }
    }

    // Answers the `stats` item of the settings page by its `message`
    // value from `manifest.toml`; any other item is the default's error.
    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        match item {
            "stats" => Ok(StatsReply::new().row("Rows in enable_log", logged_rows()?.to_string())),
            other => StatsReply::unknown_item(other),
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let matched_prefix = request.matched_prefix.as_deref();
        if query.is_empty() {
            return (QueryResponse::nothing(), Cmd::none());
        }

        // Behind the "tpl:" prefix the gadget has the launcher to
        // itself: whatever it returns is the whole result list.
        if matched_prefix.is_some() {
            let mut rows = vec![echo_entry(query)];
            if self.settled.as_deref() == Some(query) {
                rows.push(settled_entry(query));
                return (QueryResponse::results(rows), Cmd::none());
            }
            // Every search under the same task key replaces the timer
            // that still runs, so only the query the user stopped at
            // reaches `update`.
            return (QueryResponse::results(rows), settle(query));
        }

        (QueryResponse::nothing(), Cmd::none())
    }

    fn catalog(&self) -> Vec<ui::Item<Command>> {
        vec![
            ui::item("template-demo", "Template Demo")
                .subtitle("Template WASM gadget demo")
                .icon(Icon::HeroIcon("puzzle-piece".into()))
                .keywords(["template", "demo"])
                .primary("Open", Command::Demo),
        ]
    }
}

// =========================================================
// The settings page
//
// The `stats` item of the settings page in `manifest.toml` names
// the id `stats`. The host asks for it when the page
// opens and when the user refreshes the block, and `stats` above
// answers with one row per figure, each value as the text the
// page shows. An `action` item would reach `update` as
// `GadgetEvent::SettingsAction`.
// =========================================================

/// How many rows `enable_log` holds: `start` and the heartbeat task each
/// append one.
fn logged_rows() -> Result<i64, String> {
    let db = sql_storage::connection();
    let row = sql_storage::query_one(&db, "SELECT COUNT(*) FROM enable_log", &[])
        .map_err(|e| format!("query: {e}"))?;
    Ok(row.and_then(|r| r.integer(0)).unwrap_or(0))
}

// =========================================================
// Search and actions
//
// Every action carries a command: a value of `Command` that
// says what running the action does. The SDK encodes it when
// entries leave the gadget and hands the decoded value back to
// `update()` when the user runs the action. The slot an action
// sits in (`primary`, `secondary`, `copy`, `reveal`, `delete`,
// `open_settings`) decides how the user runs it: Enter,
// Cmd+Enter, Cmd+C, and so on.
// =========================================================

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Command {
    /// The demo catalog entry's primary action.
    Demo,
    /// Open a website.
    OpenUrl(String),
    /// The settle task finished for this query.
    Settled(String),
}

/// The row the `tpl:` prefix shows for `query`.
fn echo_entry(query: &str) -> Scored<Command> {
    ui::item("template-echo", query)
        .subtitle("Typed after the tpl: prefix")
        .icon(Icon::HeroIcon("puzzle-piece".into()))
        .primary("Run demo", Command::Demo)
        .scored(1000)
}

// =========================================================
// Settle task
//
// Behind `tpl:` a second row appears once the user has stopped
// typing for `SETTLE_DELAY`. `search` answers at once and starts a
// task that sleeps and then reports the query it slept for. Starting
// a task under the key of a running one drops the running one, which
// cancels its timer, so each keystroke restarts the wait. A request
// to the network (`http::fetch`, `website_metadata::lookup`)
// is awaited the same way, and needs its permission in
// `manifest.toml`; `time::sleep` needs none.
// =========================================================

/// How long the query has to stay the same before its row shows.
const SETTLE_DELAY: Duration = Duration::from_millis(300);

/// The task that waits for `SETTLE_DELAY` and reports `query`.
fn settle(query: &str) -> Cmd<Command> {
    let query = query.to_owned();
    Cmd::task("settle", async move {
        if let Err(refusal) = time::sleep(SETTLE_DELAY).await {
            warn!("the settle timer did not run: {refusal:?}");
        }
        Command::Settled(query)
    })
}

/// The row for a query the user stopped typing at.
fn settled_entry(query: &str) -> Scored<Command> {
    ui::item("template-settled", format!("Settled on \"{query}\""))
        .subtitle("Shown once typing paused")
        .icon(Icon::HeroIcon("clock".into()))
        .primary("Run demo", Command::Demo)
        .scored(900)
}

#[cfg(test)]
mod tests {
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
        let _ = testing::update(&mut gadget, GadgetEvent::Scheduled("heartbeat".into()));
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
    fn the_heartbeat_task_records_another_row() {
        let mut gadget = started();
        let cmd = testing::update(&mut gadget, GadgetEvent::Scheduled("heartbeat".into()));
        assert!(cmd.effects().is_empty());
        assert_eq!(counted_rows(&gadget), "2");
    }

    #[test]
    fn an_unknown_task_records_no_row_and_an_error() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, GadgetEvent::Scheduled("nightly".into()));
        assert_eq!(counted_rows(&gadget), "1");
        let errors = records_at(Level::Error);
        assert!(
            errors.iter().any(|m| m.contains("unknown task: nightly")),
            "{errors:?}"
        );
    }

    #[test]
    fn a_heartbeat_that_cannot_write_reports_an_error_and_does_not_panic() {
        let mut gadget = started();
        sql_storage::connection()
            .execute("DROP TABLE enable_log", &[])
            .expect("drops");
        let _ = testing::update(&mut gadget, GadgetEvent::Scheduled("heartbeat".into()));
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
    fn the_manifest_asks_for_no_permission_the_pattern_does_not_need() {
        let manifest = include_str!("../manifest.toml");
        assert!(!manifest.contains("website-metadata"), "{manifest}");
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
}
