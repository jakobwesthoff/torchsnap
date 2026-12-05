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
// - Catalog entries via `catalog()`
// - Prefix-triggered results via `search()`
// - Actions in fixed slots, each carrying a message of the
//   gadget's own `Command` type, run via `update()`; the
//   returned `Cmd` says what the launcher does next
// - Structured logging with metadata
// - Reading gadget settings via the `settings::get` host
//   import and parsing the JSON-encoded values
// - Reacting to user setting changes via
//   `GadgetEvent::Setting`
// - A settings page declared in `manifest.toml`
//   (`[[settings-page.section]]`, ADR 77) whose statistics
//   block the gadget answers through `handle_message`: the
//   host sends `settings_stats` and the SDK decodes it
//   into a `Request` variant
// - Per-gadget SQLite storage via the `sql_storage::connection` host
//   import and a `[storage.sql]` block in `manifest.toml`
//   listing migration files. The host creates the database
//   and applies migrations before `start` runs
// - Scheduled background tasks via `[[tasks]]` entries in
//   `manifest.toml`, which reach `update()` as
//   `GadgetEvent::Scheduled`. The host runs a per-gadget tokio
//   scheduler that fires them at the cron-scheduled time
// - Tests on the host target with the SDK's `testing` feature:
//   see the `tests` module at the bottom
//
// Optional capabilities (see usage snippets at the bottom of
// this file):
//
// - `website-metadata::lookup` — host-shared website metadata
//   cache. Resolves a domain to its title, description, and
//   favicon (cached and coalesced across all gadgets). Opt in
//   via `[permissions]\nwebsite-metadata = true` in
//   `manifest.toml`.
// =========================================================

use torchsnap_gadget_sdk::messaging;
use torchsnap_gadget_sdk::prelude::*;

/// The gadget's state. This one keeps none: its data lives in the SQL
/// table. A gadget with state puts it in fields here, and `start`
/// builds it.
struct TemplatePlugin;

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
        // from `GadgetEvent::Setting`; this example just logs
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
        Ok((TemplatePlugin, Cmd::none()))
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

            // The host coalesces rapid same-key writes (e.g. a
            // slider being dragged) before this fires, so it is
            // safe to react to every change; there is no need to
            // debounce on the gadget side. Push the parsed value
            // into a field here so later calls see the latest
            // state. This example just logs the change.
            GadgetEvent::Setting { key, value } => {
                info!(key = key, value = value.to_string(); "Setting `{key}` changed");
                Cmd::none()
            }

            // Each `[[tasks]]` entry in `manifest.toml` declares a
            // task `id` and a 5-field POSIX cron expression. The
            // host delivers the task's `id` when it is due. A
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
            // item's `message` from `manifest.toml` as the id. Return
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
    fn stats(&self, item: &str) -> Result<StatsReply, String> {
        match item {
            "settings_stats" => {
                Ok(StatsReply::new().row("Rows in enable_log", logged_rows()?.to_string()))
            }
            other => StatsReply::unknown_item(other),
        }
    }

    fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
    ) -> (SearchResponse<Command>, Cmd<Command>) {
        if query.is_empty() {
            return (SearchResponse::nothing(), Cmd::none());
        }

        // Behind the "tpl:" prefix the gadget has the launcher to
        // itself: whatever it returns is the whole result list.
        if matched_prefix.is_some() {
            return (
                SearchResponse::results(vec![echo_entry(query)]),
                Cmd::none(),
            );
        }

        (SearchResponse::nothing(), Cmd::none())
    }

    fn catalog(&self) -> Vec<CatalogEntry<Command>> {
        vec![CatalogEntry {
            id: "template-demo".into(),
            title: "Template Demo".into(),
            subtitle: Some("Template WASM gadget demo".into()),
            icon: Some(EntryIcon::HeroIcon("puzzle-piece".into())),
            keywords: vec!["template".into(), "demo".into()],
            actions: Actions::new().primary("Open", Command::Demo),
        }]
    }

    fn handle_message(&mut self, method: &str, payload: &str) -> Result<String, String> {
        match messaging::decode_request::<Request>(method, payload)? {
            Request::SettingsStats => messaging::to_response(&stats_rows(logged_rows()?)),
        }
    }
}

// =========================================================
// Messages from the settings page
//
// The `stats` item of the settings page in `manifest.toml`
// names the message `settings_stats`, which the host sends
// when the page opens and when the user refreshes the block.
// `handle_message` decodes each message into the `Request` enum
// below, and rejects an unknown method or a payload that does
// not fit its variant. A `stats` item takes
// `{"rows": [{"label": ..., "value": ...}]}`, an `action` item
// `{}` or `{"message": ...}`; `Err(string)` shows as the
// item's error.
// =========================================================

/// Every message the template's settings page sends.
#[derive(Debug, serde::Deserialize, PartialEq)]
#[serde(tag = "method", content = "payload", rename_all = "snake_case")]
enum Request {
    /// The rows of the Statistics block.
    SettingsStats,
}

/// How many rows `enable_log` holds: `start` and the heartbeat task each
/// append one.
fn logged_rows() -> Result<i64, String> {
    let db = sql_storage::connection();
    let row = sql_storage::query_one(&db, "SELECT COUNT(*) FROM enable_log", &[])
        .map_err(|e| format!("query: {e}"))?;
    Ok(row.and_then(|r| r.integer(0)).unwrap_or(0))
}

/// The Statistics block: one row per figure, each value as the
/// text the page shows. `enable()` and the heartbeat task both
/// append to `enable_log`.
fn stats_rows(log_rows: i64) -> serde_json::Value {
    serde_json::json!({ "rows": [{ "label": "Rows in enable_log", "value": log_rows.to_string() }] })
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
    /// Open a website, used by the website-metadata snippet.
    OpenUrl(String),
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
// Snippet: website-metadata host import
//
// Reference examples for gadgets that surface websites in
// their results. Not wired into this template's runtime
// search path — copy into your `search()` body when you
// want enriched URL entries.
//
// Manifest opt-in (uncomment in `manifest.toml`):
//
// ```toml
// [permissions]
// website-metadata = true
// ```
//
// Without that flag every lookup logs an error and falls
// back to the supplied default — the host enforces the gate
// before touching the cache.
//
// A cache entry carries its favicon as an optional asset
// reference. `AssetIcon(reference)` turns it into a row icon,
// and `favicon_or` does that with a fallback in one call.
//
// Two demos below: `favicon_or` covers the one-line
// "give me a favicon or this fallback" case, and
// `website_metadata_demo` shows the full `Metadata` match
// for gadgets that also want title/description. The raw
// WIT bindings remain available under `website_metadata_host`
// when a gadget needs to distinguish `ReachableNoData` from
// `Unreachable` or surface the underlying error string.
// =========================================================

/// Cache-first favicon-or-fallback — the canonical idiom for a
/// per-keystroke search loop.
#[allow(dead_code)]
fn website_metadata_favicon_demo(domain: &str) -> EntryIcon {
    website_metadata::favicon_or(domain, EntryIcon::HeroIcon("globe-alt".into()))
}

/// Title- and favicon-rich metadata lookup using the wrapper's
/// flattened `Metadata` enum.
///
/// Uses [`website_metadata::lookup_cached`] so the call never
/// blocks the search loop. On a cold cache `Pending` is
/// treated the same as "no data yet" — the result is suppressed
/// for this render, and the next keystroke will see the
/// populated cache. Gadgets that genuinely need to wait for the
/// fetch should swap in [`website_metadata::lookup_blocking`].
#[allow(dead_code)]
fn website_metadata_demo(domain: &str) -> Option<Scored<Command>> {
    use website_metadata::Metadata;

    let (title, icon) = match website_metadata::lookup_cached(domain) {
        Metadata::Found(entry) => {
            let title = entry.title.unwrap_or_else(|| domain.to_string());
            let icon = entry
                .favicon
                .map_or_else(|| Icon::HeroIcon("globe-alt".into()), Icon::AssetIcon);
            (title, icon)
        }
        // No cached data yet (cold cache, no metadata, unreachable,
        // or denied permission) — suppress the entry rather than
        // showing a placeholder. `lookup_cached` has already
        // scheduled the background fetch if one is warranted.
        Metadata::NoData | Metadata::Unreachable | Metadata::Pending => return None,
    };

    Some(
        ui::item(domain, title)
            .subtitle(format!("Open {domain}"))
            .icon(icon)
            .primary(
                "Open in Browser",
                Command::OpenUrl(format!("https://{domain}")),
            )
            .scored(500),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use torchsnap_gadget_sdk::logging::Level;
    use torchsnap_gadget_sdk::testing::{self, Fakes, Opened};

    fn started() -> testing::TestGadget<TemplatePlugin> {
        testing::start::<TemplatePlugin>().expect("the template starts")
    }

    /// The count the settings page shows under Statistics.
    fn logged_rows(gadget: &mut testing::TestGadget<TemplatePlugin>) -> String {
        let reply = testing::message(gadget, "settings_stats", "{}").expect("stats answer");
        let value: serde_json::Value = serde_json::from_str(&reply).expect("JSON");
        value["rows"][0]["value"]
            .as_str()
            .expect("a text value")
            .to_owned()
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
        let reply = testing::stats(gadget, "settings_stats").expect("the stats item answers");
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
        let mut gadget = started();
        assert_eq!(logged_rows(&mut gadget), "1");
    }

    #[test]
    fn the_heartbeat_task_records_another_row() {
        let mut gadget = started();
        let cmd = testing::update(&mut gadget, GadgetEvent::Scheduled("heartbeat".into()));
        assert!(cmd.effects().is_empty());
        assert_eq!(logged_rows(&mut gadget), "2");
    }

    #[test]
    fn an_unknown_task_records_no_row_and_an_error() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, GadgetEvent::Scheduled("nightly".into()));
        assert_eq!(logged_rows(&mut gadget), "1");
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
            GadgetEvent::Setting {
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
        assert_eq!(entries[0].id, "template-demo");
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
        match cmd.effects() {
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
        match cmd.effects() {
            [Effect::ShowMessage(text)] => assert!(text.starts_with("open URL: "), "{text}"),
            other => panic!("expected the failure message, got {other:?}"),
        }
        assert!(records_at(Level::Error).is_empty());
    }

    #[test]
    fn behind_the_prefix_the_query_comes_back_as_one_row() {
        let gadget = started();
        let (response, _) = testing::search_with_prefix(&gadget, "tpl:", "hello");
        assert_eq!(response.rows().len(), 1);
        assert_eq!(response.rows()[0].item.title_text(), "hello");
    }

    #[test]
    fn without_the_prefix_or_without_a_query_the_gadget_takes_no_part() {
        let gadget = started();
        assert!(testing::search(&gadget, "hello").0.is_nothing());
        assert!(
            testing::search_with_prefix(&gadget, "tpl:", "")
                .0
                .is_nothing()
        );
    }

    #[test]
    fn settings_stats_decodes_from_the_empty_payload_the_page_sends() {
        assert_eq!(
            messaging::decode_request("settings_stats", "{}"),
            Ok(Request::SettingsStats)
        );
    }

    #[test]
    fn the_stats_rows_show_the_count_as_text() {
        assert_eq!(
            stats_rows(3),
            serde_json::json!({ "rows": [{ "label": "Rows in enable_log", "value": "3" }] })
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
}
