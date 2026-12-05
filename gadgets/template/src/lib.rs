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
//   block the gadget answers in `Gadget::stats`, by the `message`
//   value of the manifest's `stats` item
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
// - Work that takes time as a task: `Cmd::task` runs a future,
//   delivers its output to `update()` as a message and the
//   message asks the launcher to search again with
//   `Cmd::refresh_search()`. `search()` itself never waits. The
//   website lookup below shows the pattern with
//   `website_metadata::lookup_async`, which needs
//   `[permissions] website-metadata = true` in `manifest.toml`
// =========================================================

use std::collections::HashMap;

use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::website_metadata::{self, Metadata};

/// The gadget's state. Its data lives in the SQL table, except for what
/// the website lookups found: those answers are kept here so that
/// `search` can show them without waiting.
struct TemplatePlugin {
    /// What the host knows about the domains `search` asked for, by
    /// domain. A domain without an entry is not answered yet, or has no
    /// usable answer.
    sites: HashMap<String, Found>,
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
        let plugin = TemplatePlugin {
            sites: HashMap::new(),
        };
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

            // The message of the lookup task `search` started. A site
            // that gives a row is stored and the launcher searches
            // again so the row appears without another keystroke; any
            // other answer changes nothing the user could see.
            GadgetEvent::Msg(Command::LookedUp {
                domain,
                found: Some(found),
            }) => {
                self.sites.insert(domain, found);
                Cmd::refresh_search()
            }
            GadgetEvent::Msg(Command::LookedUp { found: None, .. }) => Cmd::none(),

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
            let mut rows = vec![echo_entry(query)];
            let Some(domain) = bare_domain(query) else {
                return (SearchResponse::results(rows), Cmd::none());
            };
            // A domain the host has not answered yet shows no row and
            // starts the lookup. Typing the same domain again replaces the
            // running task under its key, and the host coalesces the
            // request.
            return match self.sites.get(domain) {
                Some(found) => {
                    rows.push(site_entry(domain, found));
                    (SearchResponse::results(rows), Cmd::none())
                }
                None => (SearchResponse::results(rows), lookup(domain)),
            };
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
}

// =========================================================
// The settings page
//
// The `stats` item of the settings page in `manifest.toml` names
// the message `settings_stats`. The host asks for it when the page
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
    /// Open a website, the primary action of a site row.
    OpenUrl(String),
    /// What the lookup task of `domain` found, `None` when the site gives
    /// no row.
    LookedUp {
        domain: String,
        found: Option<Found>,
    },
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
// Website lookup
//
// Behind `tpl:` a bare domain such as `example.org` also gets a
// row with the site's title and favicon. The host knows sites from
// a cache shared by all gadgets and fetches the ones it does not
// know, which takes as long as the network does, so the lookup is
// a task. `lookup_async` returns the answer once the host has it,
// and the task's message `Command::LookedUp` arrives in `update`.
//
// The grant `website-metadata = true` in `manifest.toml`'s
// `[permissions]` is what lets the host take the request; without
// it `lookup_async` returns `RequestError::Rejected`.
// =========================================================

/// A site the host reached and knows a title or a favicon for.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Found {
    /// The page title, or the domain when the page has none.
    title: String,
    /// The favicon as the asset reference `Icon::AssetIcon` takes.
    favicon: Option<String>,
}

/// `query` when it reads as a bare domain: letters, digits, `-` and
/// dots, with a dot inside it.
fn bare_domain(query: &str) -> Option<&str> {
    let characters_fit = query
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    let dot_inside = query.contains('.') && !query.starts_with('.') && !query.ends_with('.');
    (characters_fit && dot_inside).then_some(query)
}

/// The task that asks the host about `domain` and reports what it found.
fn lookup(domain: &str) -> Cmd<Command> {
    let domain = domain.to_owned();
    Cmd::task(format!("lookup:{domain}"), async move {
        let found = match website_metadata::lookup_async(&domain).await {
            Ok(Metadata::Found(entry)) => Some(Found {
                title: entry.title.unwrap_or_else(|| domain.clone()),
                favicon: entry.favicon,
            }),
            // A site without data or out of reach gets no row.
            Ok(Metadata::NoData | Metadata::Unreachable | Metadata::Pending) => None,
            Err(refusal) => {
                warn!("website lookup of {domain} failed: {refusal:?}");
                None
            }
        };
        Command::LookedUp { domain, found }
    })
}

/// The row for a site the lookup found.
fn site_entry(domain: &str, found: &Found) -> Scored<Command> {
    let icon = found
        .favicon
        .clone()
        .map_or_else(|| Icon::HeroIcon("globe-alt".into()), Icon::AssetIcon);
    ui::item(domain, found.title.clone())
        .subtitle(format!("Open {domain}"))
        .icon(icon)
        .primary(
            "Open in Browser",
            Command::OpenUrl(format!("https://{domain}")),
        )
        .scored(500)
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

    // ----- the website lookup task ---------------------------

    use torchsnap_gadget_sdk::testing::RequestKind;
    use torchsnap_gadget_sdk::torchsnap::host::website_metadata::{
        CacheEntry, LookupResult, WebsiteMetadataError,
    };

    fn hit(title: Option<&str>, favicon: Option<&str>) -> LookupResult {
        LookupResult::Hit(CacheEntry {
            title: title.map(str::to_owned),
            description: None,
            favicon: favicon.map(str::to_owned),
        })
    }

    fn row_titles(gadget: &testing::TestGadget<TemplatePlugin>, query: &str) -> Vec<String> {
        testing::search_with_prefix(gadget, "tpl:", query)
            .0
            .rows()
            .iter()
            .map(|row| row.item.title_text().to_owned())
            .collect()
    }

    #[test]
    fn a_bare_domain_starts_one_lookup_and_shows_its_row_only_once_it_answers() {
        let mut gadget = started();

        assert_eq!(row_titles(&gadget, "example.org"), ["example.org"]);
        let waiting = testing::pending();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].kind, RequestKind::Metadata);
        assert_eq!(waiting[0].target, "example.org");

        let cmd = testing::answer_metadata(
            &mut gadget,
            "example.org",
            Ok(hit(
                Some("Example Domain"),
                Some("torchsnap-favicon://x/e.png"),
            )),
        );

        assert_eq!(cmd.effects(), [Effect::RefreshSearch]);
        assert_eq!(
            row_titles(&gadget, "example.org"),
            ["example.org", "Example Domain"]
        );
        assert!(
            testing::pending().is_empty(),
            "an answered domain is not asked again"
        );
    }

    #[test]
    fn a_site_without_a_title_shows_its_domain_and_the_row_opens_it() {
        let mut gadget = started();
        let _ = row_titles(&gadget, "example.org");
        let _ = testing::answer_metadata(&mut gadget, 0, Ok(hit(None, None)));

        let (response, _) = testing::search_with_prefix(&gadget, "tpl:", "example.org");

        let row = &response.rows()[1].item;
        assert_eq!(row.title_text(), "example.org");
        assert_eq!(
            row.actions().primary,
            Some(Action::labeled(
                "Open in Browser",
                Command::OpenUrl("https://example.org".into())
            ))
        );
    }

    #[test]
    fn an_unreachable_or_empty_domain_stays_hidden_and_asks_for_no_refresh() {
        for answer in [LookupResult::Unreachable, LookupResult::ReachableNoData] {
            let mut gadget = started();
            let _ = row_titles(&gadget, "example.org");

            let cmd = testing::answer_metadata(&mut gadget, 0, Ok(answer));

            assert!(cmd.effects().is_empty());
            assert_eq!(row_titles(&gadget, "example.org"), ["example.org"]);
        }
    }

    #[test]
    fn a_lookup_the_host_refuses_is_a_warn_record_and_shows_no_row() {
        let mut gadget = started();
        let _ = row_titles(&gadget, "example.org");

        let cmd = testing::answer_metadata(
            &mut gadget,
            0,
            Err(WebsiteMetadataError::InvalidDomain("bad".into())),
        );

        assert!(cmd.effects().is_empty());
        assert_eq!(row_titles(&gadget, "example.org"), ["example.org"]);
        let warnings = records_at(Level::Warn);
        assert!(
            warnings.iter().any(|m| m.contains("example.org")),
            "{warnings:?}"
        );
    }

    #[test]
    fn a_query_that_is_no_bare_domain_starts_no_lookup() {
        let gadget = started();
        for query in [
            "hello",
            "hello world",
            "a.b c",
            ".org",
            "example.",
            "https://x.org",
        ] {
            let _ = row_titles(&gadget, query);
        }
        assert!(testing::pending().is_empty());
    }

    #[test]
    fn the_same_domain_typed_twice_keeps_one_lookup_pending() {
        let gadget = started();
        let _ = row_titles(&gadget, "example.org");
        let _ = row_titles(&gadget, "example.org");
        assert_eq!(testing::pending().len(), 1);
    }

    #[test]
    fn a_lookup_message_survives_the_json_the_host_carries_it_in() {
        let message = Command::LookedUp {
            domain: "example.org".into(),
            found: Some(Found {
                title: "Example Domain".into(),
                favicon: Some("torchsnap-favicon://x/e.png".into()),
            }),
        };
        let text = serde_json::to_string(&message).expect("encodes");
        let back: Command = serde_json::from_str(&text).expect("decodes");
        assert_eq!(back, message);
    }
}
