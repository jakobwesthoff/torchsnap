// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Bangs Gadget (WASM)
//
// Detects DuckDuckGo bang patterns (e.g. `!g`, `!yt`,
// `!crates`) anywhere in the query string and surfaces a
// single result entry that opens the corresponding service
// URL with the remaining search terms.
//
// The bang database lives in the gadget's per-gadget SQL
// storage. First `enable()` after installation fills it from
// the `assets/bang.json` file bundled inside the `.torchsnap`
// archive, so bangs answer at once, and starts a `refresh` task
// that replaces the rows with the DDG bang.js download when the
// network is reachable. Subsequent enables find the data already
// present and skip both.
//
// The settings page's "Refresh bang database" action starts the
// same download on demand via the `settings_refresh` action. A
// failed download leaves the stored rows as they are. At the first
// start it is only a warn record naming the `refresh` task, since
// being offline is normal there. A manual refresh that fails also
// reports a problem, which Settings show on the bangs card until
// a later refresh succeeds and clears it.
// =========================================================

use serde::{Deserialize, Serialize};

use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue, query_all, query_one};
use torchsnap_gadget_sdk::torchsnap::host::http_types::{HttpMethod, HttpRequest};
use torchsnap_gadget_sdk::website_metadata::Metadata;

/// Score assigned to bang results. High enough to appear
/// near the top (above mediocre fuzzy matches) but below a
/// perfect title match + heavy frecency. Matches the native
/// gadget's value 1:1.
const BANG_SCORE: u32 = 1000;

/// Path inside the gadget archive where the bundled bang
/// database lives. Loaded via `assets::read` on the first
/// start, before the network download has answered.
const BUNDLED_BANG_PATH: &str = "assets/bang.json";

/// The key of the download task. A refresh started while one runs
/// replaces it and cancels its request.
const REFRESH_TASK: &str = "refresh";

/// The key of the favicon lookup task. A search that starts one replaces
/// the one still running.
const FAVICON_TASK: &str = "favicon";

struct BangsPlugin;
define_gadget!(BangsPlugin);

// =========================================================
// The gadget
//
// Query-only: the bang database lives in SQL, so the gadget
// keeps no state of its own. `start` fills the database on
// first run.
// =========================================================

/// What a bang result's actions do. Both carry the resolved
/// search URL.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    OpenUrl(String),
    CopyUrl(String),
    /// The host looked the service's domain up, so its favicon may be in
    /// the cache now.
    FaviconReady,
    /// The refresh the settings page asked for ended.
    Refreshed(Result<(), String>),
}

/// A row for a resolved URL: the URL is its subtitle, Enter opens it
/// and Cmd+C copies it.
fn url_row(key: String, title: String, url: String) -> ui::Item<Command> {
    ui::item(key, title)
        .subtitle(url.as_str())
        .primary("Open in Browser", Command::OpenUrl(url.clone()))
        .copy(Action::labeled("Copy URL", Command::CopyUrl(url)))
}

impl Gadget for BangsPlugin {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let db = sql_storage::connection();
        let cmd = match check_has_data(&db) {
            Ok(true) => {
                info!("Bangs enabled (existing data in SQL store)");
                Cmd::none()
            }
            Ok(false) => {
                // First launch after install, or the SQL store
                // was cleared. The bundled `bang.json` makes bangs
                // answer now; the download replaces it when the
                // network is there, and being offline is normal,
                // so a failed download only warns. A missing
                // bundled file leaves the store empty and the
                // download still runs.
                if let Err(e) = import_from_builtin(&db) {
                    error!("Bangs: bundled import failed: {e}");
                }
                info!("Bangs enabled (imported bundled bang database)");
                Cmd::run(REFRESH_TASK, refresh_from_network())
            }
            Err(e) => {
                error!("Bangs enable: could not check SQL state: {e}");
                Cmd::none()
            }
        };
        Ok((BangsPlugin, cmd))
    }

    fn stop(self) {
        info!("Bangs disabled");
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::OpenUrl(url)) => match opener::open_url(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(e) => Cmd::show_message(format!("open URL: {e}")),
            },
            GadgetEvent::Msg(Command::FaviconReady) => Cmd::refresh_search(),
            GadgetEvent::Msg(Command::Refreshed(Ok(()))) => Cmd::clear_problem(),
            GadgetEvent::Msg(Command::Refreshed(Err(e))) => {
                // The note shows only the latest failure; the record keeps
                // each one in the log.
                warn!("refresh failed: {e}");
                Cmd::report_problem(format!("Refreshing the bang database failed: {e}"))
            }
            GadgetEvent::Msg(Command::CopyUrl(url)) => match clipboard::write_text(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(e) => Cmd::show_message(format!("copy URL to clipboard: {e}")),
            },
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "settings_refresh" => Cmd::task(REFRESH_TASK, async {
                    Command::Refreshed(refresh_from_network().await)
                }),
                other => {
                    warn!("The settings page ran an action bangs does not declare: {other}");
                    Cmd::show_message(format!("unknown settings action: {other}"))
                }
            },
            _ => Cmd::none(),
        }
    }

    fn stats(&self, item: &str) -> Result<StatsReply, String> {
        match item {
            "settings_stats" => {
                query_stats(&sql_storage::connection()).map(|stats| settings_stats_reply(&stats))
            }
            other => StatsReply::unknown_item(other),
        }
    }

    fn search(
        &self,
        query: &str,
        _matched_prefix: Option<&str>,
    ) -> (SearchResponse<Command>, Cmd<Command>) {
        let Some((bang_trigger, bang_token_idx)) = find_bang_token(query) else {
            return (SearchResponse::nothing(), Cmd::none());
        };

        let db = sql_storage::connection();
        let Ok(Some(bang)) = lookup_bang(&db, bang_trigger) else {
            return (SearchResponse::nothing(), Cmd::none());
        };

        let clean_query = remove_bang_token(query, bang_token_idx);

        // Build the resolved URL: either the template with
        // the query substituted, or the bare domain if there
        // is no remaining query.
        let resolved_url = if clean_query.is_empty() {
            format!("https://{}/", bang.domain)
        } else {
            let encoded = urlencoding::encode(&clean_query);
            bang.url_template.replace("{{{s}}}", &encoded)
        };

        let title = if clean_query.is_empty() {
            format!("Open {}", bang.service_name)
        } else {
            format!("Open '{}' in {}", clean_query, bang.service_name)
        };

        // Highlight the service-name span inside the title
        // so the result visually anchors on the target
        // service. The native gadget used `Utf16Positions` —
        // we compute the same UTF-16 offset list inline here
        // since a helper crate isn't available in the guest.
        let title_highlight_positions = utf16_positions_for_substring(&title, &bang.service_name);

        // The cache answers within the keystroke. A cold cache shows the
        // generic external-link icon and starts a lookup task, which the
        // host fetches for; when it ends the search runs again and finds
        // the favicon in the cache. The task has one key, so the next
        // keystroke replaces it.
        let mut lookup = Cmd::none();
        let icon = match website_metadata::lookup_cached(&bang.domain) {
            Metadata::Found(site) => site.favicon.map(EntryIcon::AssetIcon),
            Metadata::Pending => {
                let domain = bang.domain.clone();
                lookup = Cmd::task(FAVICON_TASK, async move {
                    // A refused or failed lookup leaves the generic icon,
                    // which is all the row would show without a favicon.
                    let _ = website_metadata::lookup_async(&domain).await;
                    Command::FaviconReady
                });
                None
            }
            Metadata::NoData | Metadata::Unreachable => None,
        }
        .unwrap_or_else(|| EntryIcon::HeroIcon("arrow-top-right-on-square".to_string()));

        let entry = url_row(format!("!{bang_trigger}"), title, resolved_url)
            .icon(icon.into())
            .title_highlights(title_highlight_positions)
            .scored(BANG_SCORE);

        (SearchResponse::results(vec![entry]), lookup)
    }
}

// =========================================================
// Bang lookup
// =========================================================

struct BangRecord {
    service_name: String,
    url_template: String,
    domain: String,
}

/// Look up a bang trigger in the database. `Ok(None)` for a
/// missing trigger, `Err` for a SQL-layer failure.
fn lookup_bang(db: &SqlHandle, trigger: &str) -> Result<Option<BangRecord>, String> {
    let row = query_one(
        db,
        "SELECT service_name, url_template, domain FROM bangs WHERE trigger = ?1",
        &[SqlValue::Text(trigger.to_string())],
    )
    .map_err(|e| format!("lookup bang `{trigger}`: {e}"))?;

    let Some(row) = row else {
        return Ok(None);
    };

    let service_name = row
        .text(0)
        .ok_or_else(|| format!("bang row missing service_name column for `{trigger}`"))?
        .to_string();
    let url_template = row
        .text(1)
        .ok_or_else(|| format!("bang row missing url_template column for `{trigger}`"))?
        .to_string();
    let domain = row
        .text(2)
        .ok_or_else(|| format!("bang row missing domain column for `{trigger}`"))?
        .to_string();

    Ok(Some(BangRecord {
        service_name,
        url_template,
        domain,
    }))
}

// =========================================================
// Query token parsing
//
// Pure functions, exhaustively unit-tested at the bottom of
// the file. Ported verbatim from the native gadget; no host
// dependencies.
// =========================================================

/// Find the first bang token in the query. Returns the
/// trigger (without the `!`) and the byte index of the `!`
/// in the original query string.
fn find_bang_token(query: &str) -> Option<(&str, usize)> {
    for (idx, token) in query.split_whitespace().enumerate() {
        if let Some(trigger) = token.strip_prefix('!')
            && !trigger.is_empty()
        {
            let byte_offset = byte_offset_of_token(query, idx);
            return Some((trigger, byte_offset));
        }
    }
    None
}

/// Compute the byte offset of the nth whitespace-delimited
/// token in the string.
fn byte_offset_of_token(s: &str, token_index: usize) -> usize {
    let mut current_token = 0;
    let mut in_token = false;

    for (i, ch) in s.char_indices() {
        if ch.is_whitespace() {
            in_token = false;
        } else if !in_token {
            if current_token == token_index {
                return i;
            }
            in_token = true;
            current_token += 1;
        }
    }
    0
}

/// Compute the UTF-16 code-unit offsets inside `haystack`
/// that correspond to every character of the first occurrence
/// of `needle`. Returns an empty vec if `needle` does not
/// appear. The host treats these offsets as a "highlight this
/// range" hint when rendering the result title.
///
/// Inline here rather than shared via the SDK because the
/// logic is small (~15 lines) and only one guest needs it
/// today. If a second gadget lands with the same requirement,
/// lift it into the SDK.
fn utf16_positions_for_substring(haystack: &str, needle: &str) -> Vec<u32> {
    if needle.is_empty() {
        return Vec::new();
    }
    let Some(byte_offset) = haystack.find(needle) else {
        return Vec::new();
    };

    // Walk the haystack up to `byte_offset` accumulating
    // UTF-16 code-unit counts; from there, emit one offset
    // per character of `needle`.
    let mut utf16_offset: u32 = 0;
    for ch in haystack[..byte_offset].chars() {
        utf16_offset += ch.len_utf16() as u32;
    }

    let mut positions = Vec::with_capacity(needle.chars().count());
    for ch in needle.chars() {
        positions.push(utf16_offset);
        utf16_offset += ch.len_utf16() as u32;
    }
    positions
}

/// Remove the bang token at the given byte offset. Collapses
/// any resulting runs of whitespace into a single space and
/// trims leading/trailing whitespace.
fn remove_bang_token(query: &str, bang_byte_offset: usize) -> String {
    let token_end = query[bang_byte_offset..]
        .find(char::is_whitespace)
        .map(|pos| bang_byte_offset + pos)
        .unwrap_or(query.len());

    let before = &query[..bang_byte_offset];
    let after = &query[token_end..];

    let mut result = String::with_capacity(before.len() + after.len());
    result.push_str(before);
    result.push_str(after);

    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

// =========================================================
// Data import
//
// The bang database is (re-)populated via a single
// `BEGIN` / `COMMIT` transaction bracket around ~13 000
// INSERTs. Without the explicit transaction every INSERT is
// auto-committed, which turns enable-time import into a
// multi-second freeze on first launch. The WIT `sql`
// interface does not expose a `transaction()` wrapper, so
// the guest has to manage the bracket itself.
// =========================================================

#[derive(Debug, Deserialize)]
struct BangEntry {
    t: String,
    s: String,
    u: String,
    d: String,
    #[serde(default)]
    c: Option<String>,
    #[serde(default)]
    sc: Option<String>,
    #[serde(default)]
    r: i64,
}

fn parse_bang_json(json: &str) -> Result<Vec<BangEntry>, String> {
    serde_json::from_str(json).map_err(|e| format!("parse bang.js JSON: {e}"))
}

fn import_bangs(db: &SqlHandle, entries: &[BangEntry], source: &str) -> Result<(), String> {
    db.execute("BEGIN", &[])
        .map_err(|e| format!("begin transaction: {e}"))?;

    let result = (|| -> Result<(), String> {
        db.execute("DELETE FROM bangs", &[])
            .map_err(|e| format!("clear bangs: {e}"))?;
        db.execute("DELETE FROM metadata", &[])
            .map_err(|e| format!("clear metadata: {e}"))?;

        for entry in entries {
            db.execute(
                "INSERT OR IGNORE INTO bangs \
                    (trigger, service_name, url_template, domain, category, subcategory, rank) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                &[
                    SqlValue::Text(entry.t.clone()),
                    SqlValue::Text(entry.s.clone()),
                    SqlValue::Text(entry.u.clone()),
                    SqlValue::Text(entry.d.clone()),
                    match &entry.c {
                        Some(c) => SqlValue::Text(c.clone()),
                        None => SqlValue::Null,
                    },
                    match &entry.sc {
                        Some(sc) => SqlValue::Text(sc.clone()),
                        None => SqlValue::Null,
                    },
                    SqlValue::Integer(entry.r),
                ],
            )
            .map_err(|e| format!("insert bang `{}`: {e}", entry.t))?;
        }

        // Record metadata the settings UI surfaces. Import
        // date uses SQLite's strftime for consistency with
        // the native gadget and the calculator history.
        db.execute(
            "INSERT INTO metadata (key, value) \
             VALUES ('import_date', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            &[],
        )
        .map_err(|e| format!("insert metadata import_date: {e}"))?;

        let bang_count = count_rows(db, "SELECT COUNT(*) FROM bangs")
            .map_err(|e| format!("count bangs: {e}"))?;
        let domain_count = count_rows(db, "SELECT COUNT(DISTINCT domain) FROM bangs")
            .map_err(|e| format!("count domains: {e}"))?;

        for (key, value) in [
            ("source", source.to_string()),
            ("bang_count", bang_count.to_string()),
            ("domain_count", domain_count.to_string()),
        ] {
            db.execute(
                "INSERT INTO metadata (key, value) VALUES (?1, ?2)",
                &[SqlValue::Text(key.to_string()), SqlValue::Text(value)],
            )
            .map_err(|e| format!("insert metadata key `{key}`: {e}"))?;
        }

        Ok(())
    })();

    match result {
        Ok(()) => db
            .execute("COMMIT", &[])
            .map(|_| ())
            .map_err(|e| format!("commit transaction: {e}")),
        Err(e) => {
            // Best-effort rollback. If this itself fails
            // the original error is still what matters.
            let _ = db.execute("ROLLBACK", &[]);
            Err(e)
        }
    }
}

/// Run a scalar-count SELECT and return the result. Used
/// for `SELECT COUNT(*)` / `SELECT COUNT(DISTINCT ...)`.
fn count_rows(db: &SqlHandle, sql: &str) -> Result<i64, String> {
    let row = query_one(db, sql, &[])
        .map_err(|e| format!("scalar count query: {e}"))?
        .ok_or_else(|| "scalar count returned no rows".to_string())?;
    row.integer(0)
        .ok_or_else(|| "scalar count column is not INTEGER".to_string())
}

fn check_has_data(db: &SqlHandle) -> Result<bool, String> {
    let count = count_rows(db, "SELECT COUNT(*) FROM bangs")?;
    Ok(count > 0)
}

/// Download DuckDuckGo's bang list and replace the stored bangs with it.
/// The task owns its database handle, so it does not borrow the gadget.
async fn refresh_from_network() -> Result<(), String> {
    let request = HttpRequest {
        url: "https://duckduckgo.com/bang.js".to_string(),
        method: HttpMethod::Get,
        headers: vec![],
        body: None,
        // DDG's bang.js is ~2.2 MB. The default host
        // timeout and body size limit are tuned for small
        // API responses, so we override both here.
        timeout_ms: Some(30_000),
        max_body_size: Some(10 * 1024 * 1024),
        insecure_tls: false,
    };

    let response = http::fetch_async(request)
        .await
        .map_err(|e| format!("fetch bang.js: {e:?}"))?;
    if response.status < 200 || response.status >= 300 {
        return Err(format!("DuckDuckGo returned HTTP {}", response.status));
    }
    let body = String::from_utf8(response.body)
        .map_err(|e| format!("bang.js response is not UTF-8: {e}"))?;
    let entries = parse_bang_json(&body)?;
    import_bangs(&sql_storage::connection(), &entries, "network")
}

fn import_from_builtin(db: &SqlHandle) -> Result<(), String> {
    let bytes = assets::read(BUNDLED_BANG_PATH)
        .map_err(|e| format!("read bundled `{BUNDLED_BANG_PATH}`: {e:?}"))?;
    let body =
        String::from_utf8(bytes).map_err(|e| format!("bundled bang.json is not UTF-8: {e}"))?;
    let entries = parse_bang_json(&body)?;
    import_bangs(db, &entries, "builtin")
}

// =========================================================
// Settings-UI stats
// =========================================================

#[derive(Debug)]
struct BangStats {
    import_date: Option<String>,
    source: Option<String>,
    bang_count: Option<i64>,
    domain_count: Option<i64>,
}

/// The rows of the host's settings page: only the figures the
/// database holds, in the order the former React panel showed them.
fn settings_stats_reply(stats: &BangStats) -> StatsReply {
    let mut reply = StatsReply::new();
    if let Some(count) = stats.bang_count {
        reply = reply.row("Total bangs", group_thousands(count));
    }
    if let Some(count) = stats.domain_count {
        reply = reply.row("Unique services", group_thousands(count));
    }
    if let Some(source) = &stats.source {
        let text = if source == "network" {
            "Downloaded from DuckDuckGo"
        } else {
            "Built-in fallback"
        };
        reply = reply.row("Source", text);
    }
    if let Some(date) = &stats.import_date {
        reply = reply.row("Imported", import_date_text(date));
    }
    reply
}

/// `1234567` as `1,234,567`.
fn group_thousands(count: i64) -> String {
    let digits = count.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if count < 0 {
        grouped.insert(0, '-');
    }
    grouped
}

/// `2026-11-15T10:30:00Z` as `2026-11-15 10:30`. The gadget has no
/// time zone database, so the date shows in UTC as stored. Text of
/// another shape shows unchanged.
fn import_date_text(stored: &str) -> String {
    match stored.get(..16) {
        Some(head) if head.as_bytes().get(10) == Some(&b'T') => head.replacen('T', " ", 1),
        _ => stored.to_owned(),
    }
}

fn query_stats(db: &SqlHandle) -> Result<BangStats, String> {
    let rows = query_all(db, "SELECT key, value FROM metadata", &[])
        .map_err(|e| format!("query metadata: {e}"))?;

    let get = |key: &str| -> Option<String> {
        rows.iter()
            .find(|r| r.text(0) == Some(key))
            .and_then(|r| r.text(1).map(|s| s.to_string()))
    };

    Ok(BangStats {
        import_date: get("import_date"),
        source: get("source"),
        bang_count: get("bang_count").and_then(|v| v.parse().ok()),
        domain_count: get("domain_count").and_then(|v| v.parse().ok()),
    })
}

// =========================================================
// Tests
//
// The token-parsing helpers are tested as pure functions. The
// gadget as a whole runs against the SDK's fakes: an in-memory
// database with the manifest's migrations, a canned answer for
// the bang download and an inline `bang.json` for the bundled
// fallback.
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    // ----- the gadget against the fakes ----------------------

    use torchsnap_gadget_sdk::logging::Level;
    use torchsnap_gadget_sdk::testing::{self, Fakes, Opened, RequestKind, http_ok, pending};
    use torchsnap_gadget_sdk::torchsnap::host::http_types::{HttpError, HttpResponse};
    use torchsnap_gadget_sdk::torchsnap::host::website_metadata::{CacheEntry, LookupResult};

    /// Two bangs in the shape of DuckDuckGo's `bang.js`. The real file
    /// is downloaded by `just asset-bang-data` and is not in a fresh
    /// checkout, so no test reads it.
    const BANGS: &str = r#"[
        {"t":"g","s":"Google","u":"https://www.google.com/search?q={{{s}}}","d":"www.google.com","c":"Online Services","sc":"Search","r":100},
        {"t":"yt","s":"YouTube","u":"https://www.youtube.com/results?search_query={{{s}}}","d":"www.youtube.com","r":50}
    ]"#;

    const NETWORK_URL: &str = "https://duckduckgo.com/bang.js";

    /// Start with the bundled file in the assets fake. The download the
    /// start began stays unanswered until a test answers it.
    fn started_offline() -> testing::TestGadget<BangsPlugin> {
        testing::start_with::<BangsPlugin>(|fakes| {
            fakes.put_asset(BUNDLED_BANG_PATH, BANGS.as_bytes())
        })
        .expect("bangs starts")
    }

    fn stats_rows(gadget: &testing::TestGadget<BangsPlugin>) -> Vec<(String, String)> {
        let reply = testing::stats(gadget, "settings_stats").expect("the stats item answers");
        let value = serde_json::Value::from(reply);
        value["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| {
                (
                    row["label"].as_str().expect("label").to_owned(),
                    row["value"].as_str().expect("value").to_owned(),
                )
            })
            .collect()
    }

    fn row_value(rows: &[(String, String)], label: &str) -> Option<String> {
        rows.iter()
            .find(|(name, _)| name == label)
            .map(|(_, value)| value.clone())
    }

    fn records_at(level: Level) -> Vec<String> {
        Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| record.level as u8 == level as u8)
            .map(|record| record.message)
            .collect()
    }

    #[test]
    fn an_empty_database_without_network_imports_the_bundled_bangs() {
        let gadget = started_offline();
        let rows = stats_rows(&gadget);
        assert_eq!(row_value(&rows, "Total bangs").as_deref(), Some("2"));
        assert_eq!(row_value(&rows, "Unique services").as_deref(), Some("2"));
        assert_eq!(
            row_value(&rows, "Source").as_deref(),
            Some("Built-in fallback")
        );
        assert_eq!(Fakes::current().assets_read(), [BUNDLED_BANG_PATH]);
    }

    #[test]
    fn a_restart_finds_the_data_and_does_not_import_again() {
        let mut gadget = started_offline();
        testing::restart(&mut gadget).expect("restarts");
        assert_eq!(
            Fakes::current().assets_read(),
            [BUNDLED_BANG_PATH],
            "the second start read nothing"
        );
        assert_eq!(
            row_value(&stats_rows(&gadget), "Total bangs").as_deref(),
            Some("2")
        );
    }

    /// The bangs of a network answer: one that the bundled list lacks.
    const NETWORK_BANGS: &str =
        r#"[{"t":"x","s":"X","u":"https://x.test/?q={{{s}}}","d":"x.test"}]"#;

    /// The URLs of the HTTP requests the gadget waits on.
    fn waiting_for() -> Vec<String> {
        pending()
            .into_iter()
            .filter(|request| request.kind == RequestKind::Http)
            .map(|request| request.target)
            .collect()
    }

    fn total_bangs(gadget: &testing::TestGadget<BangsPlugin>) -> Option<String> {
        row_value(&stats_rows(gadget), "Total bangs")
    }

    #[test]
    fn a_first_start_answers_from_the_bundled_bangs_before_the_network_does() {
        let gadget = started_offline();
        assert_eq!(waiting_for(), [NETWORK_URL]);
        let (response, _) = testing::search(&gadget, "!g rust");
        assert_eq!(response.rows().len(), 1);
        assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    }

    #[test]
    fn the_network_answer_replaces_the_bundled_bangs() {
        let mut gadget = started_offline();
        let cmd = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
        assert!(cmd.effects().is_empty(), "{cmd:?}");
        assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
        assert_eq!(
            row_value(&stats_rows(&gadget), "Source").as_deref(),
            Some("Downloaded from DuckDuckGo")
        );
        assert!(testing::search(&gadget, "!g rust").0.is_nothing());
        assert_eq!(testing::search(&gadget, "!x rust").0.rows().len(), 1);
    }

    #[test]
    fn a_network_error_keeps_the_bundled_bangs_and_warns_naming_the_refresh() {
        let mut gadget = started_offline();
        let _ = records_at(Level::Warn);
        let cmd = testing::answer_http(&mut gadget, NETWORK_URL, Err(HttpError::Timeout));
        assert!(
            cmd.effects().is_empty(),
            "a failed download at the start is no problem note: {cmd:?}"
        );
        assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
        assert_eq!(
            row_value(&stats_rows(&gadget), "Source").as_deref(),
            Some("Built-in fallback")
        );
        let warned = records_at(Level::Warn);
        assert!(
            warned
                .iter()
                .any(|message| message.contains("refresh") && message.contains("fetch bang.js")),
            "{warned:?}"
        );
    }

    #[test]
    fn an_http_error_status_keeps_the_bundled_bangs_and_warns() {
        let mut gadget = started_offline();
        let _ = records_at(Level::Warn);
        let cmd = testing::answer_http(
            &mut gadget,
            NETWORK_URL,
            Ok(HttpResponse {
                status: 503,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        );
        assert!(cmd.effects().is_empty(), "{cmd:?}");
        assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
        let warned = records_at(Level::Warn);
        assert!(
            warned
                .iter()
                .any(|message| message.contains("refresh") && message.contains("HTTP 503")),
            "{warned:?}"
        );
    }

    #[test]
    fn an_answer_that_is_no_bang_list_keeps_the_bundled_bangs_and_warns() {
        let mut gadget = started_offline();
        let _ = records_at(Level::Warn);
        let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok("<html>"));
        assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
        let warned = records_at(Level::Warn);
        assert!(
            warned.iter().any(|message| message.contains("refresh")),
            "{warned:?}"
        );
    }

    #[test]
    fn a_restart_with_data_asks_the_network_for_nothing() {
        let mut gadget = started_offline();
        let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
        testing::restart(&mut gadget).expect("restarts");
        assert!(waiting_for().is_empty(), "{:?}", waiting_for());
        assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
    }

    #[test]
    fn without_the_bundled_file_the_gadget_starts_empty_and_the_network_fills_it() {
        let mut gadget =
            testing::start::<BangsPlugin>().expect("start never fails on missing data");
        let errors = records_at(Level::Error);
        assert!(
            errors.iter().any(|m| m.contains("bundled import failed")),
            "{errors:?}"
        );
        assert!(testing::search(&gadget, "!x rust").0.is_nothing());
        assert_eq!(waiting_for(), [NETWORK_URL]);
        let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
        assert_eq!(testing::search(&gadget, "!x rust").0.rows().len(), 1);
    }

    #[test]
    fn the_refresh_asks_the_one_origin_the_manifest_grants() {
        let _gadget = started_offline();
        let started = Fakes::current().http_requests();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].url, NETWORK_URL);
        assert_eq!(started[0].timeout_ms, Some(30_000));
        assert_eq!(started[0].max_body_size, Some(10 * 1024 * 1024));
    }

    #[test]
    fn without_network_and_without_the_bundled_file_the_gadget_starts_empty_and_says_so() {
        let gadget = testing::start::<BangsPlugin>().expect("start never fails on missing data");
        let errors = records_at(Level::Error);
        assert!(
            errors.iter().any(|m| m.contains("bundled import failed")),
            "{errors:?}"
        );
        assert!(testing::search(&gadget, "!g rust").0.is_nothing());
    }

    #[test]
    fn a_bang_query_answers_the_resolved_url_as_a_row() {
        let gadget = started_offline();
        let (response, _) = testing::search(&gadget, "!g rust lang");
        assert_eq!(response.rows().len(), 1);
        let scored = &response.rows()[0];
        assert_eq!(scored.score, BANG_SCORE);
        assert_eq!(scored.item.key(), "!g");
        assert_eq!(scored.item.title_text(), "Open 'rust lang' in Google");
        assert_eq!(
            scored.item.subtitle_text(),
            Some("https://www.google.com/search?q=rust%20lang")
        );
    }

    #[test]
    fn a_bang_without_a_query_opens_the_service_domain() {
        let gadget = started_offline();
        let (response, _) = testing::search(&gadget, "!yt");
        let scored = &response.rows()[0];
        assert_eq!(scored.item.title_text(), "Open YouTube");
        assert_eq!(
            scored.item.subtitle_text(),
            Some("https://www.youtube.com/")
        );
    }

    #[test]
    fn the_row_shows_the_favicon_the_host_has() {
        let gadget = started_offline();
        Fakes::current().set_website(
            "www.google.com",
            LookupResult::Hit(CacheEntry {
                title: None,
                description: None,
                favicon: Some("torchsnap-favicon://localhost/g.png".into()),
            }),
        );
        let (response, _) = testing::search(&gadget, "!g x");
        assert_eq!(
            response.rows()[0].item.icon_ref(),
            Some(&Icon::AssetIcon(
                "torchsnap-favicon://localhost/g.png".into()
            ))
        );
    }

    #[test]
    fn a_row_on_a_cold_cache_asks_for_the_favicon_and_shows_it_once_it_arrives() {
        use torchsnap_gadget_sdk::testing::answer_metadata;

        let mut gadget = started_offline();
        Fakes::current().set_website("www.google.com", LookupResult::Pending);

        let (response, _) = testing::search(&gadget, "!g x");

        assert_eq!(
            response.rows()[0].item.icon_ref(),
            Some(&Icon::HeroIcon("arrow-top-right-on-square".into())),
            "the row shows the generic icon until the lookup answers"
        );
        let waiting: Vec<String> = pending()
            .into_iter()
            .filter(|request| request.kind == RequestKind::Metadata)
            .map(|request| request.target)
            .collect();
        assert_eq!(waiting, ["www.google.com"]);

        // The host's fetch fills its cache, which the fake models by
        // setting the site.
        let hit = || {
            LookupResult::Hit(CacheEntry {
                title: None,
                description: None,
                favicon: Some("torchsnap-favicon://localhost/g.png".into()),
            })
        };
        Fakes::current().set_website("www.google.com", hit());
        let cmd = answer_metadata(&mut gadget, "www.google.com", Ok(hit()));

        assert_eq!(cmd.effects(), [Effect::RefreshSearch]);
        let (response, _) = testing::search(&gadget, "!g x");
        assert_eq!(
            response.rows()[0].item.icon_ref(),
            Some(&Icon::AssetIcon(
                "torchsnap-favicon://localhost/g.png".into()
            ))
        );
    }

    #[test]
    fn a_site_the_host_found_unreachable_gets_no_lookup_and_the_generic_icon() {
        let gadget = started_offline();
        Fakes::current().set_website("www.google.com", LookupResult::Unreachable);

        let (response, _) = testing::search(&gadget, "!g x");

        assert_eq!(
            response.rows()[0].item.icon_ref(),
            Some(&Icon::HeroIcon("arrow-top-right-on-square".into()))
        );
        assert!(
            pending()
                .into_iter()
                .all(|request| request.kind != RequestKind::Metadata),
            "an answered site is not asked again"
        );
    }

    #[test]
    fn an_unknown_bang_and_a_query_without_one_take_no_part() {
        let gadget = started_offline();
        assert!(testing::search(&gadget, "!zzz rust").0.is_nothing());
        assert!(testing::search(&gadget, "rust").0.is_nothing());
    }

    fn settings_action(
        gadget: &mut testing::TestGadget<BangsPlugin>,
        action: &str,
    ) -> Cmd<Command> {
        testing::update(gadget, GadgetEvent::SettingsAction(action.into()))
    }

    #[test]
    fn the_statistics_item_reads_the_database() {
        let gadget = started_offline();
        let rows = stats_rows(&gadget);
        assert_eq!(row_value(&rows, "Total bangs").as_deref(), Some("2"));
    }

    #[test]
    fn a_statistics_item_bangs_does_not_declare_is_an_error() {
        let gadget = started_offline();
        assert_eq!(
            testing::stats(&gadget, "settings_nope").map(|_| ()),
            Err("gadget has no statistics: settings_nope".to_string())
        );
    }

    #[test]
    fn the_refresh_action_downloads_again_and_clears_the_problem_when_it_succeeds() {
        let mut gadget = started_offline();
        let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(BANGS));
        assert!(waiting_for().is_empty());
        let cmd = settings_action(&mut gadget, "settings_refresh");
        assert!(cmd.effects().is_empty(), "{cmd:?}");
        assert_eq!(waiting_for(), [NETWORK_URL]);
        let cmd = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
        assert_eq!(cmd.effects(), [Effect::ClearProblem]);
        assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
        assert_eq!(
            row_value(&stats_rows(&gadget), "Source").as_deref(),
            Some("Downloaded from DuckDuckGo")
        );
    }

    #[test]
    fn a_refresh_that_cannot_download_reports_a_problem_warns_and_keeps_the_data() {
        let mut gadget = started_offline();
        let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(BANGS));
        let _ = settings_action(&mut gadget, "settings_refresh");
        let _ = records_at(Level::Warn);
        let cmd = testing::answer_http(&mut gadget, NETWORK_URL, Err(HttpError::Timeout));
        assert!(
            matches!(
                cmd.effects(),
                [Effect::ReportProblem(text)]
                    if text.starts_with("Refreshing the bang database failed: fetch bang.js")
            ),
            "{cmd:?}"
        );
        assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
        let warned = records_at(Level::Warn);
        assert!(
            warned
                .iter()
                .any(|message| message.contains("refresh") && message.contains("fetch bang.js")),
            "{warned:?}"
        );
    }

    #[test]
    fn a_refresh_after_a_failed_one_clears_the_problem() {
        let mut gadget = started_offline();
        let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(BANGS));
        let _ = settings_action(&mut gadget, "settings_refresh");
        let failed = testing::answer_http(
            &mut gadget,
            NETWORK_URL,
            Ok(HttpResponse {
                status: 503,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        );
        assert!(
            matches!(failed.effects(), [Effect::ReportProblem(text)] if text.contains("HTTP 503")),
            "{failed:?}"
        );

        let _ = settings_action(&mut gadget, "settings_refresh");
        let succeeded = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));

        assert_eq!(succeeded.effects(), [Effect::ClearProblem]);
        assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
    }

    #[test]
    fn a_second_refresh_replaces_the_running_one() {
        let mut gadget = started_offline();
        let running = pending()[0].id;
        let _ = settings_action(&mut gadget, "settings_refresh");
        assert_eq!(waiting_for(), [NETWORK_URL], "one request is left");
        assert_eq!(Fakes::current().cancelled_requests(), [running]);
    }

    #[test]
    fn an_action_bangs_does_not_declare_says_so() {
        let mut gadget = started_offline();
        let cmd = settings_action(&mut gadget, "settings_nope");
        assert_eq!(
            cmd.effects(),
            [Effect::ShowMessage(
                "unknown settings action: settings_nope".into()
            )]
        );
    }

    #[test]
    fn opening_and_copying_a_url_dismisses() {
        let mut gadget = started_offline();
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::OpenUrl("https://a.test".into())),
        );
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::CopyUrl("https://b.test".into())),
        );
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(
            Fakes::current().opened(),
            [Opened::Url("https://a.test".into())]
        );
        assert_eq!(testing::clipboard_text().as_deref(), Some("https://b.test"));
    }

    #[test]
    fn a_failing_opener_or_clipboard_shows_the_error_and_writes_no_record_of_its_own() {
        let mut gadget = started_offline();
        records_at(Level::Error);
        Fakes::current().fail_opener(true);
        Fakes::current().fail_clipboard(true);
        let opened = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::OpenUrl("https://a.test".into())),
        );
        let copied = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::CopyUrl("https://b.test".into())),
        );
        match (opened.effects(), copied.effects()) {
            ([Effect::ShowMessage(open)], [Effect::ShowMessage(copy)]) => {
                assert!(open.starts_with("open URL: "), "{open}");
                assert!(copy.starts_with("copy URL to clipboard: "), "{copy}");
            }
            other => panic!("expected two failure messages, got {other:?}"),
        }
        assert!(records_at(Level::Error).is_empty());
    }

    #[test]
    fn url_actions_open_on_enter_and_copy_on_cmd_c() {
        let row = url_row(
            "!ddg".into(),
            "Open".into(),
            "https://duckduckgo.com/?q=rust".into(),
        );
        let actions = row.actions();
        assert_eq!(
            actions.primary,
            Some(Action::labeled(
                "Open in Browser",
                Command::OpenUrl("https://duckduckgo.com/?q=rust".into())
            ))
        );
        assert_eq!(
            actions.copy,
            Some(Action::labeled(
                "Copy URL",
                Command::CopyUrl("https://duckduckgo.com/?q=rust".into())
            ))
        );
        assert_eq!(actions.iter().count(), 2);
        assert_eq!(row.subtitle_text(), Some("https://duckduckgo.com/?q=rust"));
        assert_eq!(row.key(), "!ddg");
    }

    fn stats(source: Option<&str>) -> BangStats {
        BangStats {
            import_date: Some("2026-11-15T10:30:00Z".into()),
            source: source.map(str::to_owned),
            bang_count: Some(1_234_567),
            domain_count: Some(980),
        }
    }

    fn rows_of(reply: StatsReply) -> Vec<(String, String)> {
        let reply = serde_json::Value::from(reply);
        reply["rows"]
            .as_array()
            .expect("rows is a list")
            .iter()
            .map(|row| {
                (
                    row["label"].as_str().expect("label").to_owned(),
                    row["value"].as_str().expect("value").to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn the_settings_stats_rows_read_as_the_react_panel_did() {
        assert_eq!(
            rows_of(settings_stats_reply(&stats(Some("network")))),
            [
                ("Total bangs".to_owned(), "1,234,567".to_owned()),
                ("Unique services".to_owned(), "980".to_owned()),
                ("Source".to_owned(), "Downloaded from DuckDuckGo".to_owned()),
                ("Imported".to_owned(), "2026-11-15 10:30".to_owned()),
            ]
        );
    }

    #[test]
    fn a_source_other_than_the_network_is_the_built_in_fallback() {
        let rows = rows_of(settings_stats_reply(&stats(Some("bundled"))));
        assert_eq!(rows[2].1, "Built-in fallback");
    }

    #[test]
    fn stats_the_database_does_not_know_leave_their_rows_out() {
        let empty = BangStats {
            import_date: None,
            source: None,
            bang_count: None,
            domain_count: None,
        };
        assert_eq!(rows_of(settings_stats_reply(&empty)), []);
    }

    #[test]
    fn counts_get_thousands_separators() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn an_import_date_that_is_no_timestamp_shows_as_it_is() {
        assert_eq!(import_date_text("yesterday"), "yesterday");
    }

    // ---- find_bang_token ----------------------------------

    #[test]
    fn find_bang_token_leading() {
        let (trigger, offset) = find_bang_token("!g rust wasm").unwrap();
        assert_eq!(trigger, "g");
        assert_eq!(offset, 0);
    }

    #[test]
    fn find_bang_token_middle() {
        let (trigger, offset) = find_bang_token("rust !g wasm").unwrap();
        assert_eq!(trigger, "g");
        assert_eq!(offset, 5);
    }

    #[test]
    fn find_bang_token_trailing() {
        let (trigger, offset) = find_bang_token("rust wasm !crates").unwrap();
        assert_eq!(trigger, "crates");
        assert_eq!(offset, 10);
    }

    #[test]
    fn find_bang_token_first_of_multiple_wins() {
        let (trigger, _) = find_bang_token("!g rust !yt wasm").unwrap();
        assert_eq!(trigger, "g");
    }

    #[test]
    fn find_bang_token_bare_bang_rejected() {
        // `!` by itself has an empty trigger — not a bang.
        assert!(find_bang_token("! hello").is_none());
        assert!(find_bang_token("hello !").is_none());
    }

    #[test]
    fn find_bang_token_no_bang_present() {
        assert!(find_bang_token("plain query text").is_none());
    }

    #[test]
    fn find_bang_token_empty_query() {
        assert!(find_bang_token("").is_none());
    }

    #[test]
    fn find_bang_token_whitespace_only() {
        assert!(find_bang_token("   \t  ").is_none());
    }

    #[test]
    fn find_bang_token_preserves_trigger_case() {
        // Trigger comparison is case-insensitive at the SQL
        // layer (COLLATE NOCASE); the parsed token itself
        // is returned as-is.
        let (trigger, _) = find_bang_token("!GitHub rust").unwrap();
        assert_eq!(trigger, "GitHub");
    }

    #[test]
    fn find_bang_token_works_with_unicode_before() {
        let (trigger, offset) = find_bang_token("café !fr breakfast").unwrap();
        assert_eq!(trigger, "fr");
        // "café" is 5 bytes ("café" = c + a + f + é(2 bytes))
        // plus a space = 6. Verify by slicing.
        assert_eq!(&"café !fr breakfast"[offset..offset + 3], "!fr");
    }

    // ---- remove_bang_token --------------------------------

    #[test]
    fn remove_bang_token_leading() {
        let (_, offset) = find_bang_token("!g rust wasm").unwrap();
        assert_eq!(remove_bang_token("!g rust wasm", offset), "rust wasm");
    }

    #[test]
    fn remove_bang_token_middle_collapses_whitespace() {
        let (_, offset) = find_bang_token("rust !g wasm").unwrap();
        assert_eq!(remove_bang_token("rust !g wasm", offset), "rust wasm");
    }

    #[test]
    fn remove_bang_token_trailing() {
        let (_, offset) = find_bang_token("rust wasm !crates").unwrap();
        assert_eq!(remove_bang_token("rust wasm !crates", offset), "rust wasm");
    }

    #[test]
    fn remove_bang_token_only_bang() {
        let (_, offset) = find_bang_token("!g").unwrap();
        assert_eq!(remove_bang_token("!g", offset), "");
    }

    #[test]
    fn remove_bang_token_multi_space_collapse() {
        // Three spaces between "foo" and "bar" should
        // collapse to one even without a bang removal.
        let (_, offset) = find_bang_token("foo   !g   bar").unwrap();
        let out = remove_bang_token("foo   !g   bar", offset);
        assert_eq!(out, "foo bar");
    }

    #[test]
    fn remove_bang_token_leaves_tabs_and_newlines_collapsed() {
        let (_, offset) = find_bang_token("rust\t!g\nwasm").unwrap();
        assert_eq!(remove_bang_token("rust\t!g\nwasm", offset), "rust wasm");
    }

    // ---- byte_offset_of_token -----------------------------

    #[test]
    fn byte_offset_of_token_first() {
        assert_eq!(byte_offset_of_token("one two three", 0), 0);
    }

    #[test]
    fn byte_offset_of_token_second() {
        assert_eq!(byte_offset_of_token("one two three", 1), 4);
    }

    #[test]
    fn byte_offset_of_token_past_end() {
        // Past the last token the helper returns 0 (the
        // caller — find_bang_token — already iterated via
        // split_whitespace so it won't hit this in practice).
        assert_eq!(byte_offset_of_token("one two", 5), 0);
    }

    // ---- utf16_positions_for_substring ---------------------

    #[test]
    fn utf16_positions_ascii() {
        // "GitHub" appears at offset 5 ("Open ")
        let positions = utf16_positions_for_substring("Open GitHub", "GitHub");
        assert_eq!(positions, vec![5, 6, 7, 8, 9, 10]);
    }

    #[test]
    fn utf16_positions_with_astral_plane_character_before() {
        // "🎉" is U+1F389, which is one UTF-16 surrogate
        // pair (2 code units) but 4 UTF-8 bytes. The
        // highlight offsets must use UTF-16 units, not
        // bytes.
        let positions = utf16_positions_for_substring("🎉 Open GitHub", "GitHub");
        // "🎉" = 2 UTF-16 units, " " = 1, "Open" = 4, " " = 1 = 8.
        assert_eq!(positions[0], 8);
        assert_eq!(positions.len(), 6);
    }

    #[test]
    fn utf16_positions_needle_is_multichar_unicode() {
        // "café" contains é (1 UTF-16 unit), total 4 code units.
        let positions = utf16_positions_for_substring("Open café now", "café");
        // "Open " = 5 UTF-16 units.
        assert_eq!(positions, vec![5, 6, 7, 8]);
    }

    #[test]
    fn utf16_positions_empty_needle() {
        let positions = utf16_positions_for_substring("Open GitHub", "");
        assert!(positions.is_empty());
    }

    #[test]
    fn utf16_positions_needle_absent() {
        let positions = utf16_positions_for_substring("Open GitHub", "Twitter");
        assert!(positions.is_empty());
    }

    // ---- parse_bang_json ----------------------------------

    #[test]
    fn parse_bang_json_minimal_entry() {
        let json = r#"[{"t":"g","s":"Google","u":"https://g.co/?q={{{s}}}","d":"g.co"}]"#;
        let entries = parse_bang_json(json).expect("parse");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].t, "g");
        assert_eq!(entries[0].s, "Google");
        assert_eq!(entries[0].d, "g.co");
        assert!(entries[0].c.is_none());
        assert!(entries[0].sc.is_none());
        assert_eq!(entries[0].r, 0);
    }

    #[test]
    fn parse_bang_json_full_entry() {
        let json = r#"[{
            "t":"yt","s":"YouTube","u":"https://youtube.com/results?q={{{s}}}",
            "d":"youtube.com","c":"Entertainment","sc":"Video","r":1300
        }]"#;
        let entries = parse_bang_json(json).expect("parse");
        assert_eq!(entries[0].c.as_deref(), Some("Entertainment"));
        assert_eq!(entries[0].sc.as_deref(), Some("Video"));
        assert_eq!(entries[0].r, 1300);
    }

    #[test]
    fn parse_bang_json_empty_array() {
        let entries = parse_bang_json("[]").expect("parse empty");
        assert!(entries.is_empty());
    }

    #[test]
    fn parse_bang_json_rejects_malformed() {
        assert!(parse_bang_json("not json at all").is_err());
        assert!(parse_bang_json("[{").is_err());
    }

    #[test]
    fn parse_bang_json_requires_string_t() {
        // `t` is declared `String` (no default), so a
        // missing field must error.
        let json = r#"[{"s":"Google","u":"https://g.co/","d":"g.co"}]"#;
        assert!(parse_bang_json(json).is_err());
    }
}
