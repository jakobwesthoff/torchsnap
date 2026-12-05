// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! ZeroTier gadget entry point.
//!
//! Wires the per-gadget host imports to the domain modules:
//!
//! * `enable()` resolves the auth token, validates it, opens
//!   the SQLite history, and (on macOS) merges the official
//!   UI's `saved_networks.json`.
//! * `search()` dispatches the per-keystroke query through
//!   intent detection and the rate-limit cache, joining live
//!   daemon state with the history table to surface
//!   Connected / JoinedOffline / KnownOnly entries.
//! * `execute()` runs an action's `Command`: join or leave
//!   (decided from live state), copy the id, forget, or open
//!   the settings.
//! * `Messaging::handle()` exposes the messages of the former
//!   settings panel (refresh, reimport, forget,
//!   clear-all, validate-token, auth-state, list-known).

use std::cell::RefCell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::messaging;
use torchsnap_gadget_sdk::platform::Os;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

mod actions;
mod api;
mod auth;
mod history;
mod query;

use torchsnap_gadget_sdk::cache::{DEFAULT_TTL, RateLimitCache};

use api::{ApiError, Client, Network, NetworkStatus};
use auth::{ResolvedToken, TokenSource};
use query::{Intent, NetworkRow, NetworkState, ScoredMatch};

/// The gadget's value. `search` takes `&self` and still has to retry a
/// failed auth and refresh the network cache, so the runtime sits in a
/// `RefCell`: every borrow is released before the gadget calls the host
/// again.
struct ZeroTierPlugin {
    runtime: RefCell<Runtime>,
}

define_gadget!(ZeroTierPlugin);

// =========================================================
// Runtime state
//
// The value `start` returns holds one `Runtime`. It sits in a
// `RefCell` because `search` takes `&self` and still has to retry
// a failed auth and refresh the network cache.
// =========================================================

struct Runtime {
    /// Resolved auth-token result. `None` until the first
    /// `initialize`, which `start` runs, so it is always present on a
    /// started gadget, possibly with `TokenSource::None`.
    auth: Option<ResolvedToken>,
    /// API client built from the resolved token.
    client: Option<Client>,
    /// Last token-validation outcome (from `GET /status`).
    /// Drives the failure-state entries surfaced in
    /// `search()`.
    auth_state: AuthState,
    /// When token resolution and validation last ran. Drives
    /// the throttled retry in `search()` while `auth_state`
    /// is not `Validated`.
    last_auth_attempt: Option<Instant>,
    /// Cached `list_networks` result for up to
    /// `DEFAULT_TTL`. The slot stores the full
    /// `Result` so cache hits don't lose error context.
    network_cache: RateLimitCache<Result<Vec<Network>, String>>,
}

impl Runtime {
    fn new() -> Self {
        Self {
            auth: None,
            client: None,
            auth_state: AuthState::Unconfigured,
            last_auth_attempt: None,
            network_cache: RateLimitCache::new(DEFAULT_TTL),
        }
    }
}

/// Minimum time between two automatic auth retries. The
/// daemon may start, or its token file may appear, after the
/// gadget was enabled; retrying lets the gadget pick that up
/// without a restart. A refused connection to the loopback
/// port fails immediately, so the interval only bounds how
/// often the token files are re-read while the daemon is down.
const AUTH_RETRY_INTERVAL: Duration = Duration::from_secs(5);

/// Whether `search()` should re-run token resolution and
/// validation. A validated token is never re-checked: the
/// daemon never rotates it.
fn auth_retry_due(state: AuthState, last_attempt: Option<Instant>, now: Instant) -> bool {
    if state == AuthState::Validated {
        return false;
    }
    match last_attempt {
        None => true,
        Some(at) => now.duration_since(at) >= AUTH_RETRY_INTERVAL,
    }
}

/// Whether this search should retry auth. Only queries about
/// ZeroTier retry, so unrelated searches never pay for token
/// reads or a status call.
fn should_retry_auth(
    runtime: &Runtime,
    intent: &Intent,
    known: &[NetworkRow],
    now: Instant,
) -> bool {
    query::addresses_zerotier(intent, known)
        && auth_retry_due(runtime.auth_state, runtime.last_auth_attempt, now)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum AuthState {
    /// No token resolved yet, or auto-detection found nothing
    /// and no manual paste is configured.
    #[default]
    Unconfigured,
    /// Token resolved and validated against `GET /status`.
    Validated,
    /// Token resolved but the daemon rejected it.
    Rejected,
    /// Token resolved but the daemon could not be reached
    /// at validation time.
    DaemonUnreachable,
}

// =========================================================
// One-time setup shared by `start` and the manual-token
// re-resolve path. Resolves the token, validates it, opens
// the SQLite handle, and merges `saved_networks.json` on
// macOS.
// =========================================================

fn initialize(runtime: &mut Runtime) {
    runtime.last_auth_attempt = Some(Instant::now());
    let resolved = auth::resolve();
    runtime.auth = Some(resolved.clone());

    if matches!(resolved.source, TokenSource::None) {
        runtime.auth_state = AuthState::Unconfigured;
        runtime.client = None;
        return;
    }

    let client = Client::new(resolved.token.clone());
    runtime.auth_state = match client.status() {
        Ok(_) => AuthState::Validated,
        Err(ApiError::AuthRejected) => AuthState::Rejected,
        Err(ApiError::DaemonUnreachable(_)) => AuthState::DaemonUnreachable,
        Err(_) => AuthState::DaemonUnreachable,
    };
    runtime.client = Some(client);

    // Merge `saved_networks.json` only on macOS — that file
    // is a private cache of the official macOS UI and does
    // not exist on Linux or Windows.
    if matches!(torchsnap_gadget_sdk::platform::current_os(), Os::Macos) {
        let _ = merge_saved_networks();
    }
}

fn merge_saved_networks() -> Result<usize, String> {
    let path =
        torchsnap_gadget_sdk::path_resolver::resolve("${xdg-config}/ZeroTier/saved_networks.json")
            .map_err(|e| format!("resolve saved_networks path: {e:?}"))?;
    let bytes =
        torchsnap_gadget_sdk::filesystem::read_file(&path).map_err(|e| format!("read: {e:?}"))?;
    let json = String::from_utf8(bytes).map_err(|e| format!("utf8: {e}"))?;
    let db = history::connection();
    history::import_saved_networks(&db, &json, now_ms())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// =========================================================
// Search
// =========================================================

/// What an entry's actions do. Network commands carry the bare
/// network id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Command {
    /// Leave the network if joined, join it otherwise. Decided
    /// from live state when the action runs, not when the entry
    /// was built.
    Toggle(String),
    CopyId(String),
    /// Leave (if joined) and drop the history row.
    Forget(String),
    /// The fix for a missing or rejected token is the token
    /// field in the settings.
    OpenSettings,
}

// Query-only gadget: it keeps no catalog entries.
impl Gadget for ZeroTierPlugin {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let mut runtime = Runtime::new();
        initialize(&mut runtime);
        let zerotier = ZeroTierPlugin {
            runtime: RefCell::new(runtime),
        };
        Ok((zerotier, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(command) => match self.run(command) {
                Ok(cmd) => cmd,
                Err(failure) => Cmd::show_message(failure),
            },
            GadgetEvent::Setting { key, .. } if key == "manualToken" => {
                // The user pasted a new token; re-resolve and
                // re-validate against the daemon.
                let runtime = self.runtime.get_mut();
                runtime.network_cache.invalidate();
                initialize(runtime);
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn search(
        &self,
        query: &str,
        _matched_prefix: Option<&str>,
    ) -> (SearchResponse<Command>, Cmd<Command>) {
        let intent = query::intent_for(query);
        if matches!(intent, Intent::None) {
            return (SearchResponse::nothing(), Cmd::none());
        }

        // Remembered networks come from the local history table,
        // so they are available even while the daemon is down.
        // They decide whether the query is about ZeroTier at all.
        let known = load_known_rows();
        let known_rows = merge_live_and_known(&[], &known);

        {
            let mut runtime = self.runtime.borrow_mut();
            if should_retry_auth(&runtime, &intent, &known_rows, Instant::now()) {
                initialize(&mut runtime);
                runtime.network_cache.invalidate();
            }
        }

        let runtime = self.runtime.borrow();
        let entries = build_search_entries(&runtime, &intent, &known, &known_rows);
        let response = if entries.is_empty() {
            SearchResponse::nothing()
        } else {
            SearchResponse::results(entries)
        };
        (response, Cmd::none())
    }

    fn handle_message(&mut self, method: &str, payload: &str) -> Result<String, String> {
        let reply = self.answer(messaging::decode_request::<Request>(method, payload)?)?;
        messaging::to_response(&reply)
    }
}

impl ZeroTierPlugin {
    /// Run the action of a result row.
    fn run(&self, command: Command) -> Result<Cmd<Command>, String> {
        match command {
            Command::OpenSettings => Ok(Cmd::open_settings()),

            // Copy is independent of the daemon, network cache,
            // and history table, so it works even when auth isn't
            // configured (the user can still copy an id from a
            // synthetic-Join entry, for example).
            Command::CopyId(network_id) => {
                torchsnap_gadget_sdk::clipboard::write_text(&network_id)
                    .map_err(|e| format!("clipboard write: {e}"))?;
                Ok(Cmd::dismiss())
            }

            Command::Toggle(network_id) => {
                change_membership(&self.runtime, &network_id, |runtime, client, db, joined| {
                    if joined {
                        actions::disconnect(client, &network_id)
                    } else {
                        let name_hint = lookup_name_hint(runtime, &network_id);
                        actions::connect(client, db, &network_id, &name_hint, now_ms())
                    }
                })
            }

            Command::Forget(network_id) => {
                change_membership(&self.runtime, &network_id, |_, client, db, joined| {
                    actions::forget(client, db, &network_id, joined)
                })
            }
        }
    }
}

/// Run a daemon-side change for one network. Hands `change` the
/// runtime, the API client, the history database and whether the
/// network is currently joined, and invalidates the network cache
/// afterwards so the next search shows the new state.
fn change_membership(
    runtime: &RefCell<Runtime>,
    network_id: &str,
    change: impl FnOnce(&Runtime, &Client, &SqlHandle, bool) -> Result<(), String>,
) -> Result<Cmd<Command>, String> {
    let runtime = runtime.borrow_mut();
    let Some(client) = runtime.client.as_ref() else {
        return Err("ZeroTier auth not configured".into());
    };
    let client = client.clone();
    let db = history::connection();
    let live = current_live_state(&runtime);
    let currently_joined = live.iter().any(|n| n.id.eq_ignore_ascii_case(network_id));
    let result = change(&runtime, &client, &db, currently_joined);
    runtime.network_cache.invalidate();
    result?;
    Ok(Cmd::dismiss())
}

// =========================================================
// Search-entry assembly
// =========================================================

/// `known` is the raw history table; `known_rows` is the same
/// data as `KnownOnly` rows, used to decide whether a failure
/// entry applies before any daemon call.
fn build_search_entries(
    runtime: &Runtime,
    intent: &Intent,
    known: &[history::HistoryRow],
    known_rows: &[NetworkRow],
) -> Vec<Scored<Command>> {
    if let Some(failure) = failure_entry(runtime, intent, known_rows) {
        return vec![failure];
    }

    let live = current_live_state(runtime);
    let rows = merge_live_and_known(&live, known);

    match intent {
        Intent::None => Vec::new(),
        Intent::Match(q) => query::match_networks(q, &rows)
            .into_iter()
            .map(|m| scored_match_to_entry(&m))
            .collect(),
        Intent::JoinById(id) => {
            // If the id maps to an existing row, surface that
            // row (Connected / JoinedOffline / KnownOnly) —
            // no synthetic entry. Otherwise produce the
            // synthetic Connect entry.
            if let Some(row) = rows.iter().find(|r| r.id == *id) {
                vec![scored_match_to_entry(&ScoredMatch {
                    row: row.clone(),
                    score: query::base_score_for(row.state) + 50,
                    title_highlight_positions: vec![],
                })]
            } else {
                vec![synthetic_connect_entry(id)]
            }
        }
    }
}

/// The warning entry for an unusable auth state, shown only
/// for queries about ZeroTier (see
/// [`query::addresses_zerotier`]) so unrelated searches stay
/// clean. Token problems link to the settings panel where the
/// token is pasted. A stopped daemon is informational only:
/// nothing in Torchsnap can start it, and `search()` retries
/// on its own once it runs.
fn failure_entry(
    runtime: &Runtime,
    intent: &Intent,
    known: &[NetworkRow],
) -> Option<Scored<Command>> {
    // Enter opens the settings; the entry has nothing else to do,
    // so the `open_settings` slot stays empty.
    let (title, opens_settings) = match runtime.auth_state {
        AuthState::Validated => return None,
        AuthState::Unconfigured => ("ZeroTier token not configured", true),
        AuthState::Rejected => ("ZeroTier authentication failed", true),
        AuthState::DaemonUnreachable => ("ZeroTier daemon not running", false),
    };
    if !query::addresses_zerotier(intent, known) {
        return None;
    }
    let row = ui::item(format!("failure:{title}"), title)
        .icon(Icon::HeroIcon("exclamation-triangle".into()));
    let row = if opens_settings {
        row.primary("Open settings", Command::OpenSettings)
    } else {
        row
    };
    Some(row.scored(1))
}

/// Gives a network row its actions: Enter joins or leaves (`label`
/// says which), Cmd+C copies the id, and Cmd+Backspace forgets the
/// network when `forget` is set.
fn with_network_actions(
    row: ui::Item<Command>,
    network_id: &str,
    label: &str,
    forget: bool,
) -> ui::Item<Command> {
    let row = row
        .primary(label, Command::Toggle(network_id.to_string()))
        .copy(Action::labeled(
            "Copy network id",
            Command::CopyId(network_id.to_string()),
        ));
    if forget {
        row.delete(Action::labeled(
            "Forget",
            Command::Forget(network_id.to_string()),
        ))
    } else {
        row
    }
}

// Bundled ZeroTier brand glyph in `assets/icon.svg`. The host
// bridge resolves this gadget-relative path to the launcher's
// `torchsnap-gadget://` asset URL automatically; see the WIT
// docs on `entry-icon::asset-icon`. The SVG itself is a CC0
// derivative — see `assets/ATTRIBUTIONS.md`.
fn network_icon() -> Icon {
    Icon::AssetIcon("assets/icon.svg".into())
}

// Title shape: `<network-name> · <ZeroTier action>`. The name
// leads so fuzzy-match highlights stay at the start and the
// network identity is what the user scans for; the action
// suffix disambiguates rows of the same name in different
// states (Connected vs. Stored).
const SUFFIX_DISCONNECT: &str = " · Disconnect ZeroTier Network";
const SUFFIX_CONNECT: &str = " · Connect to ZeroTier Network";

fn synthetic_connect_entry(id: &str) -> Scored<Command> {
    let row = ui::item(query::entry_id(id), format!("{id} · Join ZeroTier Network"))
        .subtitle("Not yet known — will join on activation")
        .icon(network_icon());
    with_network_actions(row, id, "Join", false).scored(query::SYNTHETIC_CONNECT_SCORE)
}

fn scored_match_to_entry(m: &ScoredMatch) -> Scored<Command> {
    let row = &m.row;
    let (subtitle, primary_label, suffix) = match row.state {
        NetworkState::Connected => {
            let addrs = row.assigned_addresses.join(", ");
            let subtitle = if addrs.is_empty() {
                "Connected".to_string()
            } else {
                format!("Connected · {addrs}")
            };
            (subtitle, "Disconnect", SUFFIX_DISCONNECT)
        }
        NetworkState::JoinedOffline(status) => {
            let badge = match status {
                NetworkStatus::RequestingConfiguration => "Connecting…",
                NetworkStatus::AccessDenied => "Access denied",
                NetworkStatus::AuthenticationRequired => "Authentication required",
                NetworkStatus::NotFound => "Network not found",
                NetworkStatus::PortError => "Port error",
                NetworkStatus::Unknown => "Unknown status",
                NetworkStatus::Ok => "Connected",
            };
            (badge.to_string(), "Disconnect", SUFFIX_DISCONNECT)
        }
        NetworkState::KnownOnly => ("Stored".to_string(), "Connect", SUFFIX_CONNECT),
    };

    // Anonymous networks (no name set in Central, or first
    // sighting before the daemon fetched config) substitute
    // the id so the title never renders with a leading
    // separator and a void before it.
    let display_name: &str = if row.name.is_empty() {
        &row.id
    } else {
        &row.name
    };

    // Highlights came from matching `row.name`, which now
    // sits at the head of the title — no offset shift needed.
    let title_highlight_positions = m.title_highlight_positions.clone();

    let item = ui::item(query::entry_id(&row.id), format!("{display_name}{suffix}"))
        .subtitle(format!("{} · {}", subtitle, row.id))
        .icon(network_icon())
        .title_highlights(title_highlight_positions);
    with_network_actions(item, &row.id, primary_label, true).scored(m.score)
}

// =========================================================
// State assembly helpers
// =========================================================

fn current_live_state(runtime: &Runtime) -> Vec<Network> {
    let Some(client) = runtime.client.as_ref() else {
        return Vec::new();
    };
    let client = client.clone();
    // The closure runs only on cache miss (TTL = 1s), so the
    // SQL upserts below fire at most once per second per
    // session — not per keystroke. `upsert_observed` itself
    // preserves any previously-captured name when the current
    // observation has no name yet, so calling it on every
    // observation is safe: it captures the name on whatever
    // refresh first carries one.
    let result = runtime.network_cache.get_or_fetch(move || {
        let outcome = client
            .list_networks()
            .map_err(|e| format!("list_networks: {e}"));
        if let Ok(nets) = &outcome {
            let db = history::connection();
            let now = now_ms();
            for net in nets {
                let _ = history::upsert_observed(&db, net, now);
            }
        }
        outcome
    });
    result.unwrap_or_default()
}

fn load_known_rows() -> Vec<history::HistoryRow> {
    let db = history::connection();
    history::list_all(&db).unwrap_or_default()
}

fn merge_live_and_known(live: &[Network], known: &[history::HistoryRow]) -> Vec<NetworkRow> {
    // Live state wins; known-only entries fill in.
    let mut by_id: std::collections::HashMap<String, NetworkRow> = std::collections::HashMap::new();
    for net in live {
        by_id.insert(net.id.clone(), NetworkRow::from_live(net));
    }
    for row in known {
        if !by_id.contains_key(&row.id) {
            by_id.insert(
                row.id.clone(),
                NetworkRow {
                    id: row.id.clone(),
                    name: row.name.clone(),
                    state: NetworkState::KnownOnly,
                    assigned_addresses: vec![],
                },
            );
        }
    }
    by_id.into_values().collect()
}

fn lookup_name_hint(runtime: &Runtime, id: &str) -> String {
    let live = current_live_state(runtime);
    if let Some(net) = live.iter().find(|n| n.id == id) {
        return net.name.clone();
    }
    // Fall back to history.
    let db = history::connection();
    if let Ok(rows) = history::list_all(&db)
        && let Some(r) = rows.iter().find(|r| r.id == id)
    {
        return r.name.clone();
    }
    String::new()
}

// =========================================================
// Messages
//
// The host routes `handle-message` calls here. The manifest
// declares no settings page, so nothing sends these messages
// until it does (ADR 0078). Method dispatch lives below.
// =========================================================

#[derive(Serialize)]
struct AuthStateResponse {
    state: &'static str,
    source: &'static str,
    /// `true` on macOS so the settings UI can show the
    /// "Re-import from ZeroTier UI" button only on the
    /// platform where `saved_networks.json` exists.
    is_macos: bool,
}

#[derive(Serialize)]
struct KnownNetwork {
    id: String,
    name: String,
    last_seen: i64,
    last_status: Option<String>,
    /// `connected`, `joined-offline`, or `known-only`.
    /// Resolved by joining the history row against the
    /// cached live state — keeps the per-row status badge
    /// consistent between the launcher results and the
    /// settings list.
    state: &'static str,
}

/// Every method the former ZeroTier settings panel called.
#[derive(Debug, serde::Deserialize, PartialEq)]
#[serde(tag = "method", content = "payload", rename_all = "snake_case")]
enum Request {
    /// Drop the cached live network list so the next search
    /// asks the daemon again.
    Refresh,
    /// Merge the networks from the daemon's saved-networks file
    /// into the history.
    Reimport,
    /// Leave (if joined) and forget one network.
    Forget { id: String },
    /// Delete the whole history.
    ClearAll,
    /// The current auth state only.
    ValidateToken,
    /// The auth state plus where the token came from.
    AuthState,
    /// Every known network with its live state.
    ListKnown,
}

impl ZeroTierPlugin {
    /// Answer one message of the former settings panel.
    fn answer(&self, request: Request) -> Result<serde_json::Value, String> {
        let runtime = &self.runtime;
        match request {
            Request::Refresh => {
                runtime.borrow().network_cache.invalidate();
                Ok(serde_json::json!({ "ok": true }))
            }

            Request::Reimport => {
                let inserted = merge_saved_networks().map_err(|e| e.to_string())?;
                Ok(serde_json::json!({ "inserted": inserted }))
            }

            Request::Forget { id } => {
                let runtime = runtime.borrow();
                let Some(client) = runtime.client.as_ref() else {
                    return Err("ZeroTier auth not configured".into());
                };
                let live = current_live_state(&runtime);
                let joined = live.iter().any(|n| n.id == id);
                actions::forget(client, &history::connection(), &id, joined)?;
                Ok(serde_json::json!({ "ok": true }))
            }

            Request::ClearAll => {
                history::clear_all(&history::connection())?;
                Ok(serde_json::json!({ "ok": true }))
            }

            Request::ValidateToken => {
                let runtime = runtime.borrow();
                Ok(serde_json::json!({ "state": auth_state_name(runtime.auth_state) }))
            }

            Request::AuthState => {
                let runtime = runtime.borrow();
                let source = match runtime.auth.as_ref().map(|a| a.source) {
                    Some(TokenSource::AutoDetected) => "auto",
                    Some(TokenSource::ManualPaste) => "manual",
                    _ => "none",
                };
                let is_macos = matches!(torchsnap_gadget_sdk::platform::current_os(), Os::Macos);
                serde_json::to_value(AuthStateResponse {
                    state: auth_state_name(runtime.auth_state),
                    source,
                    is_macos,
                })
                .map_err(|e| e.to_string())
            }

            Request::ListKnown => {
                let runtime = runtime.borrow();
                let live = current_live_state(&runtime);
                let known = load_known_rows();
                let mut by_id = std::collections::HashMap::new();
                for net in &live {
                    by_id.insert(net.id.clone(), net);
                }
                let networks: Vec<KnownNetwork> = known
                    .iter()
                    .map(|row| {
                        let state = match by_id.get(&row.id) {
                            Some(net) if net.status == NetworkStatus::Ok => "connected",
                            Some(_) => "joined-offline",
                            None => "known-only",
                        };
                        KnownNetwork {
                            id: row.id.clone(),
                            name: row.name.clone(),
                            last_seen: row.last_seen,
                            last_status: row.last_status.clone(),
                            state,
                        }
                    })
                    .collect();
                serde_json::to_value(networks).map_err(|e| e.to_string())
            }
        }
    }
}

/// The auth state as the settings panel names it.
fn auth_state_name(state: AuthState) -> &'static str {
    match state {
        AuthState::Validated => "validated",
        AuthState::Rejected => "rejected",
        AuthState::Unconfigured => "unconfigured",
        AuthState::DaemonUnreachable => "daemon-unreachable",
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_gadget_sdk::messaging;

    // ----- the gadget against the fakes ----------------------

    use torchsnap_gadget_sdk::logging::Level;
    use torchsnap_gadget_sdk::testing::{self, Fakes};
    use torchsnap_gadget_sdk::torchsnap::host::filesystem::FsError;
    use torchsnap_gadget_sdk::torchsnap::host::http_types::{HttpMethod, HttpResponse};

    const STATUS_URL: &str = "http://localhost:9993/status";
    const NETWORK_URL: &str = "http://localhost:9993/network";
    const JOINED_ID: &str = "8056c2e21c000001";

    fn answer(status: u16, body: &str) -> HttpResponse {
        HttpResponse {
            status,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
        }
    }

    fn joined_networks() -> String {
        format!(r#"[{{"id":"{JOINED_ID}","name":"home","status":"OK"}}]"#)
    }

    /// A daemon that accepts the manual token and knows one network.
    fn start_validated() -> testing::TestGadget<ZeroTierPlugin> {
        testing::start_with::<ZeroTierPlugin>(|fakes| {
            fakes.set_setting("manualToken", "\"secret\"");
            fakes.respond_http(
                STATUS_URL,
                answer(200, r#"{"address":"abcdef1234","online":true}"#),
            );
            fakes.respond_http(NETWORK_URL, answer(200, &joined_networks()));
        })
        .expect("zerotier starts")
    }

    fn start_without_token() -> testing::TestGadget<ZeroTierPlugin> {
        testing::start::<ZeroTierPlugin>().expect("zerotier starts")
    }

    fn auth_state_of(gadget: &mut testing::TestGadget<ZeroTierPlugin>) -> AuthState {
        testing::with_gadget(gadget, |zerotier| zerotier.runtime.borrow().auth_state)
    }

    fn titles(gadget: &testing::TestGadget<ZeroTierPlugin>, query: &str) -> Vec<String> {
        let (response, _) = testing::search(gadget, query);
        response
            .rows()
            .iter()
            .map(|row| row.item.title_text().to_owned())
            .collect()
    }

    fn errors() -> Vec<String> {
        Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| record.level as u8 == Level::Error as u8)
            .map(|record| record.message)
            .collect()
    }

    #[test]
    fn without_a_token_the_gadget_starts_unconfigured_and_warns_only_about_zerotier_queries() {
        let mut gadget = start_without_token();
        assert_eq!(auth_state_of(&mut gadget), AuthState::Unconfigured);
        assert_eq!(
            titles(&gadget, "zerotier"),
            ["ZeroTier token not configured"]
        );
        assert!(titles(&gadget, "firefox").is_empty());
        assert!(
            Fakes::current().http_requests().is_empty(),
            "no daemon call without a token"
        );
    }

    #[test]
    fn a_token_the_daemon_accepts_validates() {
        let mut gadget = start_validated();
        assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
        assert_eq!(
            titles(&gadget, "home"),
            ["home · Disconnect ZeroTier Network"]
        );
    }

    #[test]
    fn a_token_the_daemon_rejects_is_reported() {
        let mut gadget = testing::start_with::<ZeroTierPlugin>(|fakes| {
            fakes.set_setting("manualToken", "\"wrong\"");
            fakes.respond_http(STATUS_URL, answer(401, ""));
        })
        .expect("starts");
        assert_eq!(auth_state_of(&mut gadget), AuthState::Rejected);
        assert_eq!(
            titles(&gadget, "zerotier"),
            ["ZeroTier authentication failed"]
        );
    }

    #[test]
    fn a_daemon_that_does_not_answer_is_reported_as_not_running() {
        let mut gadget = testing::start_with::<ZeroTierPlugin>(|fakes| {
            fakes.set_setting("manualToken", "\"secret\"");
        })
        .expect("starts");
        assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);
        assert_eq!(titles(&gadget, "zerotier"), ["ZeroTier daemon not running"]);
    }

    #[test]
    fn pasting_a_token_validates_it_without_a_restart() {
        let mut gadget = start_without_token();
        let fakes = Fakes::current();
        fakes.set_setting("manualToken", "\"secret\"");
        fakes.respond_http(
            STATUS_URL,
            answer(200, r#"{"address":"abcdef1234","online":true}"#),
        );
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Setting {
                key: "manualToken".into(),
                value: serde_json::json!("secret"),
            },
        );
        assert!(cmd.effects().is_empty());
        assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
    }

    /// The command behind the Forget action of the row titled `title`.
    fn forget_command_of(gadget: &testing::TestGadget<ZeroTierPlugin>, query: &str) -> Command {
        let (response, _) = testing::search(gadget, query);
        response
            .rows()
            .iter()
            .find_map(|row| {
                row.item
                    .actions()
                    .delete
                    .as_ref()
                    .map(|a| a.command.clone())
            })
            .expect("a row with a Forget action")
    }

    #[test]
    fn a_search_about_zerotier_retries_auth_once_the_interval_has_passed() {
        let mut gadget = testing::start_with::<ZeroTierPlugin>(|fakes| {
            fakes.set_setting("manualToken", "\"secret\"");
        })
        .expect("starts");
        assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);

        // The daemon comes up. A search inside the interval does not ask
        // it, one after the interval does.
        let fakes = Fakes::current();
        fakes.respond_http(
            STATUS_URL,
            answer(200, r#"{"address":"abcdef1234","online":true}"#),
        );
        fakes.respond_http(NETWORK_URL, answer(200, &joined_networks()));
        let _ = titles(&gadget, "zerotier");
        assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);

        testing::with_gadget(&mut gadget, |zerotier| {
            let past = Instant::now()
                .checked_sub(AUTH_RETRY_INTERVAL * 2)
                .expect("the clock has run for more than the interval");
            zerotier.runtime.borrow_mut().last_auth_attempt = Some(past);
        });
        assert!(
            titles(&gadget, "zerotier").is_empty(),
            "no failure entry once the daemon accepts the token"
        );
        assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
        assert_eq!(
            titles(&gadget, "home"),
            ["home · Disconnect ZeroTier Network"]
        );
    }

    #[test]
    fn forgetting_a_joined_network_from_its_row_leaves_it_and_drops_the_history_row() {
        let mut gadget = start_validated();
        let command = forget_command_of(&gadget, "home");
        assert_eq!(command, Command::Forget(JOINED_ID.into()));
        let remembered = history::list_all(&history::connection()).expect("history reads");
        assert!(remembered.iter().any(|row| row.id == JOINED_ID));

        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(command));
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        let requests = Fakes::current().http_requests();
        let leave = requests.last().expect("a request");
        assert_eq!(leave.url, format!("{NETWORK_URL}/{JOINED_ID}"));
        assert!(matches!(leave.method, HttpMethod::Delete), "{leave:?}");
        let remembered = history::list_all(&history::connection()).expect("history reads");
        assert!(remembered.iter().all(|row| row.id != JOINED_ID));
    }

    #[test]
    fn a_file_outside_the_granted_token_paths_is_not_readable() {
        let _gadget = start_without_token();
        Fakes::current().put_file("/etc/hosts", b"127.0.0.1 localhost");
        assert!(matches!(
            torchsnap_gadget_sdk::filesystem::read_file("/etc/hosts"),
            Err(FsError::PermissionDenied(_))
        ));
    }

    #[test]
    fn toggling_a_joined_network_leaves_it_and_dismisses() {
        let mut gadget = start_validated();
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::Toggle(JOINED_ID.into())),
        );
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        let requests = Fakes::current().http_requests();
        let [leave] = requests.last_chunk().expect("a request");
        assert_eq!(leave.url, format!("{NETWORK_URL}/{JOINED_ID}"));
        assert!(matches!(leave.method, HttpMethod::Delete), "{leave:?}");
        assert!(
            leave
                .headers
                .contains(&("X-ZT1-Auth".to_owned(), "secret".to_owned())),
            "{leave:?}"
        );
    }

    #[test]
    fn toggling_a_network_that_is_not_joined_joins_it_and_records_a_placeholder() {
        let mut gadget = start_validated();
        let fakes = Fakes::current();
        let other = "8056c2e21c000002";
        fakes.respond_http(&format!("{NETWORK_URL}/{other}"), answer(200, "{}"));
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Toggle(other.into())));
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        let requests = fakes.http_requests();
        let [join] = requests.last_chunk().expect("a request");
        assert_eq!(join.url, format!("{NETWORK_URL}/{other}"));
        assert!(matches!(join.method, HttpMethod::Post), "{join:?}");
        assert_eq!(join.body.as_deref(), Some(b"{}".as_slice()));
        assert!(
            join.headers
                .contains(&("X-ZT1-Auth".to_owned(), "secret".to_owned())),
            "{join:?}"
        );
        let rows = history::list_all(&history::connection()).expect("history reads");
        let row = rows
            .iter()
            .find(|row| row.id == other)
            .expect("placeholder row");
        assert_eq!(
            row.last_status.as_deref(),
            Some("\"REQUESTING_CONFIGURATION\"")
        );
    }

    #[test]
    fn forgetting_a_network_without_a_client_fails_with_that_message_and_no_record_of_its_own() {
        let mut gadget = start_without_token();
        for command in [
            Command::Toggle(JOINED_ID.into()),
            Command::Forget(JOINED_ID.into()),
        ] {
            let cmd = testing::update(&mut gadget, GadgetEvent::Msg(command));
            assert_eq!(
                cmd.effects(),
                [Effect::ShowMessage("ZeroTier auth not configured".into())]
            );
        }
        assert!(errors().is_empty());
    }

    #[test]
    fn copying_an_id_writes_the_clipboard_and_a_failing_clipboard_shows_the_error() {
        let mut gadget = start_without_token();
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::CopyId(JOINED_ID.into())),
        );
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some(JOINED_ID));

        Fakes::current().fail_clipboard(true);
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::CopyId(JOINED_ID.into())),
        );
        match cmd.effects() {
            [Effect::ShowMessage(text)] => assert!(text.starts_with("clipboard write: "), "{text}"),
            other => panic!("expected the failure message, got {other:?}"),
        }
    }

    #[test]
    fn the_settings_entry_opens_the_settings() {
        let mut gadget = start_without_token();
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::OpenSettings));
        assert_eq!(cmd.effects(), [Effect::OpenSettings]);
    }

    #[test]
    fn the_settings_panel_reads_the_auth_state_and_the_platform() {
        let mut gadget = start_validated();
        let state = testing::message(&mut gadget, "validate_token", "{}").expect("answers");
        assert_eq!(state, r#"{"state":"validated"}"#);
        let auth = testing::message(&mut gadget, "auth_state", "{}").expect("answers");
        let auth: serde_json::Value = serde_json::from_str(&auth).expect("JSON");
        assert_eq!(
            auth,
            serde_json::json!({"state": "validated", "source": "manual", "is_macos": true})
        );
        Fakes::current().set_platform(
            torchsnap_gadget_sdk::torchsnap::host::platform::Os::Linux,
            torchsnap_gadget_sdk::torchsnap::host::platform::Arch::X8664,
        );
        let auth = testing::message(&mut gadget, "auth_state", "{}").expect("answers");
        assert!(auth.contains(r#""is_macos":false"#), "{auth}");
    }

    #[test]
    fn the_settings_panel_lists_known_networks_and_clears_them() {
        let mut gadget = start_validated();
        let db = sql_storage::connection();
        db.execute(
            "INSERT INTO networks (id, name, first_seen, last_seen) VALUES ('aaaaaaaaaaaaaaaa', 'old', 1, 2)",
            &[],
        )
        .expect("inserts");
        let listed = testing::message(&mut gadget, "list_known", "{}").expect("answers");
        assert!(listed.contains(r#""state":"known-only""#), "{listed}");
        assert_eq!(
            testing::message(&mut gadget, "clear_all", "{}").expect("clears"),
            r#"{"ok":true}"#
        );
        assert_eq!(
            testing::message(&mut gadget, "list_known", "{}").expect("answers"),
            "[]"
        );
    }

    #[test]
    fn the_settings_panel_cannot_forget_or_reimport_without_what_it_needs() {
        let mut gadget = start_without_token();
        let error = testing::message(&mut gadget, "forget", r#"{"id":"aaaaaaaaaaaaaaaa"}"#)
            .expect_err("no client");
        assert_eq!(error, "ZeroTier auth not configured");
        let error = testing::message(&mut gadget, "reimport", "{}").expect_err("no path variable");
        assert!(error.contains("saved_networks"), "{error}");
        assert_eq!(
            testing::message(&mut gadget, "refresh", "{}").expect("answers"),
            r#"{"ok":true}"#
        );
    }

    #[test]
    fn settings_requests_decode_from_the_payloads_the_panel_sends() {
        assert_eq!(
            messaging::decode_request("forget", r#"{"id":"8056c2e21c000001"}"#),
            Ok(Request::Forget {
                id: "8056c2e21c000001".into()
            })
        );
        for (method, request) in [
            ("refresh", Request::Refresh),
            ("reimport", Request::Reimport),
            ("clear_all", Request::ClearAll),
            ("validate_token", Request::ValidateToken),
            ("auth_state", Request::AuthState),
            ("list_known", Request::ListKnown),
        ] {
            assert_eq!(
                messaging::decode_request(method, "{}"),
                Ok(request),
                "{method}"
            );
        }
    }

    #[test]
    fn forget_without_an_id_is_rejected() {
        messaging::decode_request::<Request>("forget", "{}").expect_err("id is required");
    }

    #[test]
    fn auth_state_names_match_the_settings_panel() {
        assert_eq!(auth_state_name(AuthState::Validated), "validated");
        assert_eq!(auth_state_name(AuthState::Rejected), "rejected");
        assert_eq!(auth_state_name(AuthState::Unconfigured), "unconfigured");
        assert_eq!(
            auth_state_name(AuthState::DaemonUnreachable),
            "daemon-unreachable"
        );
    }

    fn runtime_with(state: AuthState) -> Runtime {
        let mut runtime = Runtime::new();
        runtime.auth_state = state;
        runtime
    }

    const FAILING_STATES: [AuthState; 3] = [
        AuthState::Unconfigured,
        AuthState::Rejected,
        AuthState::DaemonUnreachable,
    ];

    fn id_intent() -> Intent {
        Intent::JoinById("abcdef0123456789".into())
    }

    fn remembered(name: &str) -> NetworkRow {
        NetworkRow {
            id: "aaaa000000000001".into(),
            name: name.into(),
            state: NetworkState::KnownOnly,
            assigned_addresses: vec![],
        }
    }

    // ---- failure_entry ---------------------------------------

    #[test]
    fn unrelated_query_shows_no_failure_entry() {
        let known = [remembered("starling-lab")];
        for state in FAILING_STATES {
            let runtime = runtime_with(state);
            let intent = Intent::Match("firefox".into());
            assert!(
                failure_entry(&runtime, &intent, &known).is_none(),
                "{state:?}"
            );
        }
    }

    #[test]
    fn empty_query_shows_no_failure_entry() {
        for state in FAILING_STATES {
            let runtime = runtime_with(state);
            assert!(
                failure_entry(&runtime, &Intent::None, &[]).is_none(),
                "{state:?}"
            );
        }
    }

    #[test]
    fn zerotier_queries_show_the_failure_entry() {
        let known = [remembered("starling-lab")];
        let intents = [
            id_intent(),
            Intent::Match("zerotier".into()),
            Intent::Match("starling".into()),
        ];
        for state in FAILING_STATES {
            let runtime = runtime_with(state);
            for intent in &intents {
                assert!(
                    failure_entry(&runtime, intent, &known).is_some(),
                    "{state:?} {intent:?}"
                );
            }
        }
    }

    #[test]
    fn validated_auth_shows_no_failure_entry() {
        let runtime = runtime_with(AuthState::Validated);
        assert!(failure_entry(&runtime, &id_intent(), &[]).is_none());
    }

    #[test]
    fn network_actions_toggle_copy_and_forget_the_network() {
        let row = with_network_actions(ui::item("k", "t"), "8056c2e21c000001", "Disconnect", true);
        let actions = row.actions();
        assert_eq!(
            actions.primary,
            Some(Action::labeled(
                "Disconnect",
                Command::Toggle("8056c2e21c000001".into())
            ))
        );
        assert_eq!(
            actions.copy,
            Some(Action::labeled(
                "Copy network id",
                Command::CopyId("8056c2e21c000001".into())
            ))
        );
        assert_eq!(
            actions.delete,
            Some(Action::labeled(
                "Forget",
                Command::Forget("8056c2e21c000001".into())
            ))
        );
        assert_eq!(actions.iter().count(), 3);
    }

    #[test]
    fn synthetic_join_entry_cannot_be_forgotten() {
        let entry = synthetic_connect_entry("8056c2e21c000001");
        assert_eq!(entry.item.key(), query::entry_id("8056c2e21c000001"));
        assert_eq!(entry.score, query::SYNTHETIC_CONNECT_SCORE);
        assert_eq!(
            entry.item.actions().primary.as_ref().map(|a| &a.command),
            Some(&Command::Toggle("8056c2e21c000001".into()))
        );
        assert!(entry.item.actions().copy.is_some());
        assert!(entry.item.actions().delete.is_none());
    }

    #[test]
    fn daemon_unreachable_entry_has_no_action() {
        let runtime = runtime_with(AuthState::DaemonUnreachable);
        let entry =
            failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
        assert_eq!(entry.item.title_text(), "ZeroTier daemon not running");
        assert_eq!(entry.item.actions().iter().count(), 0);
    }

    #[test]
    fn token_problems_link_to_the_settings() {
        for (state, title) in [
            (AuthState::Unconfigured, "ZeroTier token not configured"),
            (AuthState::Rejected, "ZeroTier authentication failed"),
        ] {
            let runtime = runtime_with(state);
            let entry =
                failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
            assert_eq!(entry.item.title_text(), title);
            assert_eq!(
                entry.item.actions().primary,
                Some(Action::labeled("Open settings", Command::OpenSettings))
            );
            assert_eq!(entry.item.actions().iter().count(), 1);
        }
    }

    #[test]
    fn open_settings_asks_the_host_to_open_the_settings() {
        let runtime = runtime_with(AuthState::Unconfigured);
        let entry =
            failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
        let command = entry
            .item
            .into_parts()
            .actions
            .primary
            .expect("settings action")
            .command;
        let mut gadget = start_without_token();
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(command));
        assert_eq!(cmd.effects(), [Effect::OpenSettings]);
    }

    #[test]
    fn failure_entry_ranks_below_every_network_result() {
        let runtime = runtime_with(AuthState::DaemonUnreachable);
        let entry =
            failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
        assert!(entry.score < query::SYNTHETIC_CONNECT_SCORE);
        assert!(entry.item.key().starts_with("failure:"));
    }

    // ---- auth_retry_due --------------------------------------

    #[test]
    fn failed_auth_is_retried_once_the_interval_has_passed() {
        let now = Instant::now();
        let recent = now
            .checked_sub(Duration::from_secs(1))
            .expect("process has run for longer than a second");
        let stale = now
            .checked_sub(AUTH_RETRY_INTERVAL)
            .expect("process has run for longer than the retry interval");

        assert!(!auth_retry_due(
            AuthState::DaemonUnreachable,
            Some(recent),
            now
        ));
        assert!(auth_retry_due(
            AuthState::DaemonUnreachable,
            Some(stale),
            now
        ));
        assert!(auth_retry_due(AuthState::Unconfigured, None, now));
    }

    #[test]
    fn validated_auth_is_never_retried() {
        assert!(!auth_retry_due(AuthState::Validated, None, Instant::now()));
    }

    // ---- should_retry_auth -----------------------------------

    #[test]
    fn zerotier_query_retries_failed_auth() {
        let runtime = runtime_with(AuthState::DaemonUnreachable);
        let known = [remembered("starling-lab")];
        for intent in [
            id_intent(),
            Intent::Match("zero".into()),
            Intent::Match("starling".into()),
        ] {
            assert!(
                should_retry_auth(&runtime, &intent, &known, Instant::now()),
                "{intent:?}"
            );
        }
    }

    #[test]
    fn unrelated_query_never_retries_auth() {
        let runtime = runtime_with(AuthState::DaemonUnreachable);
        let known = [remembered("starling-lab")];
        for intent in [Intent::None, Intent::Match("firefox".into())] {
            assert!(
                !should_retry_auth(&runtime, &intent, &known, Instant::now()),
                "{intent:?}"
            );
        }
    }

    #[test]
    fn retry_respects_the_interval_after_an_attempt() {
        let now = Instant::now();
        let mut runtime = runtime_with(AuthState::DaemonUnreachable);
        runtime.last_auth_attempt = Some(now);
        assert!(!should_retry_auth(&runtime, &id_intent(), &[], now));
    }

    #[test]
    fn validated_auth_is_not_retried_for_zerotier_queries() {
        let runtime = runtime_with(AuthState::Validated);
        assert!(!should_retry_auth(
            &runtime,
            &id_intent(),
            &[],
            Instant::now()
        ));
    }
}
