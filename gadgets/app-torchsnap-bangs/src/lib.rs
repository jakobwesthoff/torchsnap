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
// same download on demand via the `refresh` action. A
// failed download leaves the stored rows as they are. At the first
// start it is only a warn record naming the `refresh` task, since
// being offline is normal there. A manual refresh that fails also
// reports a problem, which Settings show on the bangs card until
// a later refresh succeeds and clears it.
// =========================================================

use serde::{Deserialize, Serialize};

use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue, query_all, query_one};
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

/// The key of the favicon lookup task. A query that starts one replaces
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
            GadgetEvent::Msg(Command::FaviconReady) => Cmd::rerun_query(),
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
                "refresh" => Cmd::task(REFRESH_TASK, async {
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

    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        match item {
            "stats" => {
                query_stats(&sql_storage::connection()).map(|stats| settings_stats_reply(&stats))
            }
            other => StatsReply::unknown_item(other),
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let Some((bang_trigger, bang_token_idx)) = find_bang_token(query) else {
            return (QueryResponse::nothing(), Cmd::none());
        };

        let db = sql_storage::connection();
        let Ok(Some(bang)) = lookup_bang(&db, bang_trigger) else {
            return (QueryResponse::nothing(), Cmd::none());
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

        // Highlight the service name so the result visually
        // anchors on the target service. Both forms of the title
        // end with it, so its span is known; a query that names
        // the service keeps its own text unhighlighted.
        let service_start = title.len() - bang.service_name.len();
        let title_highlight_positions = ui::highlight::range(&title, service_start..title.len());

        // The cache answers within the keystroke. A cold cache shows the
        // generic external-link icon and starts a lookup task, which the
        // host fetches for; when it ends the query runs again and finds
        // the favicon in the cache. The task has one key, so the next
        // keystroke replaces it.
        let mut lookup = Cmd::none();
        let icon = match website_metadata::lookup_cached(&bang.domain) {
            Metadata::Found(site) => site.favicon.map(Icon::AssetIcon),
            Metadata::Pending => {
                let domain = bang.domain.clone();
                lookup = Cmd::task(FAVICON_TASK, async move {
                    // A refused or failed lookup leaves the generic icon,
                    // which is all the row would show without a favicon.
                    let _ = website_metadata::lookup(&domain).await;
                    Command::FaviconReady
                });
                None
            }
            // No data, unreachable, and any outcome a later SDK names.
            _ => None,
        }
        .unwrap_or_else(|| Icon::HeroIcon("arrow-top-right-on-square".to_string()));

        let entry = url_row(format!("!{bang_trigger}"), title, resolved_url)
            .icon(icon)
            .title_highlights(title_highlight_positions)
            .scored(BANG_SCORE);

        (QueryResponse::results(vec![entry]), lookup)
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
    // DDG's bang.js is ~2.2 MB. The default host
    // timeout and body size limit are tuned for small
    // API responses, so we override both here.
    let request = http::Request::get("https://duckduckgo.com/bang.js")
        .timeout(std::time::Duration::from_secs(30))
        .max_body_bytes(10 * 1024 * 1024);

    let response = http::fetch(request)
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
mod tests;
