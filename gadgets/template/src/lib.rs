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
// - Catalog entries via `entries()`
// - Prefix-triggered results via `search()`
// - Actions in fixed slots, each carrying a command of the
//   gadget's own `Command` type, run via `execute()`
// - Structured logging with metadata
// - Reading gadget settings via the `settings::get` host
//   import and parsing the JSON-encoded values
// - Reacting to user setting changes via the
//   `on_setting_changed` lifecycle export
// - A settings page declared in `manifest.toml`
//   (`[[settings-page.section]]`, ADR 77) whose statistics
//   block the gadget answers via the SDK's `Messaging` trait:
//   the host sends `settings_stats` and the SDK decodes it
//   into a `Request` variant
// - Per-gadget SQLite storage via the `sql_storage::connection` host
//   import and a `[storage.sql]` block in `manifest.toml`
//   listing migration files. The host creates the database
//   and applies migrations before the guest's `enable()` runs
// - Scheduled background tasks via `[[tasks]]` entries in
//   `manifest.toml` and the `tasks::run-task` guest export.
//   The host runs a per-gadget tokio scheduler that fires
//   the export at the cron-scheduled time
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

use torchsnap_gadget_sdk::prelude::*;

struct TemplatePlugin;
define_legacy_gadget!(TemplatePlugin);

impl Lifecycle for TemplatePlugin {
    fn enable() -> Result<(), String> {
        // Read each setting once at startup so internal state
        // matches whatever the user configured (or whatever
        // `manifest.toml`'s `[settings]` defaults set). For
        // settings read frequently from a hot path, cache the
        // parsed value in a `static` `AtomicBool` / `OnceLock`
        // and refresh it from `on_setting_changed` below; this
        // example just logs the values to keep the wiring
        // visible.
        let greeting: String = settings::get_or_else("greeting", || "(unset)".into());
        let verbose: bool = settings::get_or("verbose", false);

        // Append a row recording this enable. The host
        // initializes the database before enable() runs, so
        // sql_storage::connection() is always ready.
        {
            let db = sql_storage::connection();
            if let Err(e) = db.execute("INSERT INTO enable_log DEFAULT VALUES", &[]) {
                warn!("recording enable timestamp failed: {e}");
            }
        }

        // Typed fields sit next to the message in the console.
        info!(greeting = greeting, verbose = verbose; "Template gadget enabled");
        Ok(())
    }

    fn disable() {
        info!("Template gadget disabled");
    }

    fn on_setting_changed(key: String, value: String) {
        // The host coalesces rapid same-key writes (e.g. a
        // slider being dragged) before this fires, so it is
        // safe to react to every invocation — there is no
        // need to debounce on the gadget side. Push the
        // parsed value into your in-memory cache here so
        // subsequent reads see the latest state. This example
        // just logs the change.
        info!(key = key, value = value; "Setting `{key}` changed");
    }
}

// =========================================================
// Scheduled background tasks
//
// Each `[[tasks]]` entry in `manifest.toml` declares a
// task `id` and a 5-field POSIX cron expression. The host
// fires `run_task(id)` at the cron-scheduled times. Match
// on `task_id` and dispatch to whatever work the task is
// supposed to do.
//
// Returning `Err(string)` is logged by the host but does
// NOT auto-disable the gadget — scheduled tasks are
// best-effort background work.
// =========================================================

impl TasksGuest for TemplatePlugin {
    fn run_task(task_id: String) -> Result<(), String> {
        match task_id.as_str() {
            // The `heartbeat` task fires every 5 minutes per
            // the manifest schedule. It records a row in the
            // SQL table and logs the timestamp so gadget
            // authors can see the scheduler firing in
            // devtools.
            "heartbeat" => {
                let db = sql_storage::connection();
                db.execute("INSERT INTO enable_log DEFAULT VALUES", &[])
                    .map_err(|e| format!("insert: {e}"))?;
                info!("Heartbeat fired");
                Ok(())
            }
            other => Err(format!("unknown task: {other}")),
        }
    }
}

// =========================================================
// Messages from the settings page
//
// The `stats` item of the settings page in `manifest.toml`
// names the message `settings_stats`, which the host sends
// when the page opens and when the user refreshes the block.
// The SDK decodes each message into the `Request` enum below
// before `handle` runs, and rejects an unknown method or a
// payload that does not fit its variant. A `stats` item takes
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

impl Messaging for TemplatePlugin {
    type Request = Request;

    fn handle(request: Request) -> Result<serde_json::Value, String> {
        match request {
            Request::SettingsStats => {
                let db = sql_storage::connection();
                let row = sql_storage::query_one(&db, "SELECT COUNT(*) FROM enable_log", &[])
                    .map_err(|e| format!("query: {e}"))?;
                let count = row.and_then(|r| r.integer(0)).unwrap_or(0);
                Ok(stats_rows(count))
            }
        }
    }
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
// `execute()` when the user runs the action. The slot an action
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

impl Search for TemplatePlugin {
    type Command = Command;

    fn entries() -> Vec<CatalogEntry<Command>> {
        vec![CatalogEntry {
            id: "template-demo".into(),
            title: "Template Demo".into(),
            subtitle: Some("Template WASM gadget demo".into()),
            icon: Some(EntryIcon::HeroIcon("puzzle-piece".into())),
            keywords: vec!["template".into(), "demo".into()],
            actions: Actions::new().primary("Open", Command::Demo),
        }]
    }

    fn search(query: String, matched_prefix: Option<String>) -> SearchResponse<Command> {
        if query.is_empty() {
            return SearchResponse::nothing();
        }

        // Behind the "tpl:" prefix the gadget has the launcher to
        // itself: whatever it returns is the whole result list.
        if matched_prefix.is_some() {
            return SearchResponse::results(vec![echo_entry(&query)]);
        }

        SearchResponse::nothing()
    }

    fn execute(command: Command) -> Result<Cmd<Never>, String> {
        match command {
            Command::Demo => {
                info!("Executed the demo entry");
            }
            Command::OpenUrl(url) => {
                opener::open_url(&url).map_err(|e| format!("open URL: {e}"))?;
            }
        }
        Ok(Cmd::dismiss())
    }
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
    use torchsnap_gadget_sdk::messaging;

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

    #[test]
    fn a_query_without_the_prefix_takes_no_part() {
        assert!(
            <TemplatePlugin as Search>::search("hello".into(), None)
                .results
                .is_none()
        );
    }

    #[test]
    fn the_prefix_answers_the_echo_row() {
        let response = <TemplatePlugin as Search>::search("hello".into(), Some("tpl:".into()));
        assert_eq!(response.results.expect("rows").len(), 1);
    }

    #[test]
    fn an_empty_query_takes_no_part() {
        assert!(
            <TemplatePlugin as Search>::search(String::new(), Some("tpl:".into()))
                .results
                .is_none()
        );
    }
}
