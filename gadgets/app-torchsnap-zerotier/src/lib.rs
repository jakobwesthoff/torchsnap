// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! ZeroTier gadget entry point.
//!
//! Wires the per-gadget host imports to the domain modules:
//!
//! * `start()` resolves the auth token, opens the SQLite history,
//!   and (on macOS) merges the official UI's `saved_networks.json`.
//!   The daemon is asked in tasks: one validates the token, one
//!   reads the networks.
//! * `query()` dispatches the per-keystroke query through
//!   intent detection, joining the last list of live networks
//!   with the history table to surface Connected / JoinedOffline /
//!   KnownOnly entries. It never waits for the daemon: a list
//!   older than a second starts the poll task, whose message
//!   stores the new list and asks the launcher to query again.
//! * An action runs as a `Command`: join or leave (decided from
//!   the networks the daemon lists when the task runs), copy the
//!   id, forget, or open the settings. Join, leave and forget
//!   dismiss the launcher and run in a task.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::platform::Os;
use torchsnap_gadget_sdk::prelude::*;

mod actions;
mod api;
mod auth;
mod history;
mod query;

use torchsnap_gadget_sdk::cache::DEFAULT_TTL;

use api::{ApiError, Client, Network, NetworkStatus};
use query::{Intent, NetworkRow, NetworkState, ScoredMatch};

/// The gadget's value.
struct ZeroTierGadget {
    runtime: Runtime,
}

define_gadget!(ZeroTierGadget);

// =========================================================
// Runtime state
//
// The value `start` returns holds one `Runtime`.
// =========================================================

struct Runtime {
    /// API client built from the resolved token.
    client: Option<Client>,
    /// What the daemon last said about the token: the outcome of
    /// `GET /status`, or of a poll that the daemon refused after it.
    /// Drives the failure-state entries surfaced in `query()`.
    auth_state: AuthState,
    /// When token resolution and validation last ran. Drives
    /// the throttled retry in `query()` while `auth_state`
    /// is not `Validated`.
    last_auth_attempt: Option<Instant>,
    /// The last list of live networks and the task that refreshes it.
    networks: NetworkList,
}

/// What the gadget knows about the daemon's networks. `query` reads it
/// and starts a poll when it is stale; the message of the poll task
/// replaces it.
#[derive(Default)]
struct NetworkList {
    /// The last answer of `GET /network` and when it arrived, or `None`
    /// before the first one. The slot keeps the full `Result` so a
    /// failure is not lost.
    latest: Option<(Instant, Result<Vec<Network>, PollFailure>)>,
    /// A poll task runs. `query` runs on every keystroke and starting a
    /// task under the key of a running one would restart its request, so
    /// it starts none while this is set.
    polling: bool,
    /// Something happened that the last answer predates (an action ran,
    /// the token changed), so the list is stale whatever its age.
    expired: bool,
}

/// Why a poll brought no list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PollFailure {
    reason: String,
    /// What the failure says about the daemon or the token. `None` for one
    /// that says nothing, such as an answer that took too long.
    auth_state: Option<AuthState>,
}

impl From<ApiError> for PollFailure {
    fn from(error: ApiError) -> Self {
        Self {
            reason: format!("list the networks: {error}"),
            auth_state: match error {
                ApiError::AuthRejected => Some(AuthState::Rejected),
                ApiError::DaemonUnreachable(_) => Some(AuthState::DaemonUnreachable),
                _ => None,
            },
        }
    }
}

impl NetworkList {
    /// Whether a query should start a poll.
    fn poll_due(&self) -> bool {
        let aged = self
            .latest
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= DEFAULT_TTL);
        !self.polling && (self.expired || aged)
    }

    /// Make the next query poll, however young the list is.
    fn invalidate(&mut self) {
        self.expired = true;
    }
}

impl Runtime {
    fn new() -> Self {
        Self {
            client: None,
            auth_state: AuthState::Unconfigured,
            last_auth_attempt: None,
            networks: NetworkList::default(),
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

/// Whether `query()` should re-run token resolution and
/// validation. A validated token is not re-checked until a poll fails on
/// it, and a check that still runs is not started twice.
fn auth_retry_due(state: AuthState, last_attempt: Option<Instant>, now: Instant) -> bool {
    if matches!(state, AuthState::Validated | AuthState::Checking) {
        return false;
    }
    match last_attempt {
        None => true,
        Some(at) => now.duration_since(at) >= AUTH_RETRY_INTERVAL,
    }
}

/// Whether this query should retry auth. Only queries about
/// ZeroTier retry, so unrelated queries never pay for token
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum AuthState {
    /// No token resolved yet, or auto-detection found nothing
    /// and no manual paste is configured.
    #[default]
    Unconfigured,
    /// Token resolved, and the task that asks the daemon about it has
    /// not answered yet. No failure entry shows while it runs.
    Checking,
    /// Token resolved and validated against `GET /status`.
    Validated,
    /// Token resolved but the daemon rejected it.
    Rejected,
    /// Token resolved but the daemon could not be reached.
    DaemonUnreachable,
}

// =========================================================
// Setup shared by `start` and the manual-token re-resolve
// path. Resolves the token, builds the client and merges
// `saved_networks.json` on macOS. The daemon is asked in
// tasks, so this returns the client that still has to be
// validated.
// =========================================================

fn initialize(runtime: &mut Runtime) -> Option<Client> {
    runtime.last_auth_attempt = Some(Instant::now());
    let Some(token) = auth::resolve() else {
        runtime.auth_state = AuthState::Unconfigured;
        runtime.client = None;
        return None;
    };

    let client = Client::new(token);
    runtime.auth_state = AuthState::Checking;
    runtime.client = Some(client.clone());

    // Merge `saved_networks.json` only on macOS — that file
    // is a private cache of the official macOS UI and does
    // not exist on Linux or Windows.
    if matches!(torchsnap_gadget_sdk::platform::current_os(), Os::Macos) {
        let _ = merge_saved_networks();
    }
    Some(client)
}

/// Resolve the token anew and start the task that validates it. The
/// networks listed under the old token are dropped: the poll running for
/// it is cancelled and the next query polls again.
fn begin_auth(runtime: &mut Runtime) -> Cmd<Command> {
    runtime.networks.polling = false;
    runtime.networks.invalidate();
    let cancel_poll = Cmd::cancel(POLL_TASK);
    match initialize(runtime) {
        Some(client) => Cmd::batch([cancel_poll, check_auth(client)]),
        None => cancel_poll,
    }
}

/// The task that asks the daemon whether it accepts the token.
fn check_auth(client: Client) -> Cmd<Command> {
    Cmd::task(AUTH_TASK, async move {
        let state = match client.status().await {
            Ok(_) => AuthState::Validated,
            Err(ApiError::AuthRejected) => AuthState::Rejected,
            Err(_) => AuthState::DaemonUnreachable,
        };
        Command::AuthChecked(state)
    })
}

/// The task that reads the networks the daemon is joined to.
fn poll_networks(client: Client) -> Cmd<Command> {
    Cmd::task(POLL_TASK, async move {
        Command::Polled(client.list_networks().await.map_err(PollFailure::from))
    })
}

/// The poll task when the list is stale and a client exists, with the
/// list marked as being polled.
fn poll_if_due(runtime: &mut Runtime) -> Option<Cmd<Command>> {
    let client = runtime.client.clone()?;
    if !runtime.networks.poll_due() {
        return None;
    }
    runtime.networks.polling = true;
    Some(poll_networks(client))
}

/// Task keys. A task started under the key of a running one replaces it.
const AUTH_TASK: &str = "auth";
const POLL_TASK: &str = "poll";

fn merge_saved_networks() -> Result<usize, String> {
    let path =
        torchsnap_gadget_sdk::path_resolver::resolve("${xdg-config}/ZeroTier/saved_networks.json")
            .map_err(|e| format!("resolve saved_networks path: {e}"))?;
    let bytes = torchsnap_gadget_sdk::filesystem::read(&path)
        .map_err(|e| format!("read the saved networks: {e}"))?;
    let json =
        String::from_utf8(bytes).map_err(|e| format!("read the saved networks as UTF-8: {e}"))?;
    let db = history::connection();
    history::import_saved_networks(&db, &json)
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
    /// The message of the token check: what the daemon said.
    AuthChecked(AuthState),
    /// The message of the poll task: the list of networks the daemon is
    /// joined to, or why it could not be read.
    Polled(Result<Vec<Network>, PollFailure>),
    /// The message of a join, leave or forget task: how it ended.
    Changed(Result<(), String>),
}

// Query-only gadget: it keeps no catalog entries.
impl Gadget for ZeroTierGadget {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let mut runtime = Runtime::new();
        let mut tasks = Vec::new();
        if let Some(client) = initialize(&mut runtime) {
            runtime.networks.polling = true;
            tasks.push(check_auth(client.clone()));
            tasks.push(poll_networks(client));
        }
        let zerotier = ZeroTierGadget { runtime };
        Ok((zerotier, Cmd::batch(tasks)))
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(command) => self.run(command),
            GadgetEvent::SettingChanged { key, .. } if key == "manual_token" => {
                // The user pasted a new token; re-resolve and
                // re-validate against the daemon.
                begin_auth(&mut self.runtime)
            }
            _ => Cmd::none(),
        }
    }

    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let intent = query::intent_for(query);
        if matches!(intent, Intent::None) {
            return (QueryResponse::nothing(), Cmd::none());
        }

        // Remembered networks come from the local history table,
        // so they are available even while the daemon is down.
        // They decide whether the query is about ZeroTier at all.
        let known = load_known_rows();
        let known_rows = merge_live_and_known(&[], &known);

        let mut tasks = Vec::new();
        if should_retry_auth(&self.runtime, &intent, &known_rows, Instant::now()) {
            tasks.push(begin_auth(&mut self.runtime));
        }
        tasks.extend(poll_if_due(&mut self.runtime));

        let entries = build_search_entries(&self.runtime, &intent, &known, &known_rows);
        let response = if entries.is_empty() {
            QueryResponse::nothing()
        } else {
            QueryResponse::results(entries)
        };
        (response, Cmd::batch(tasks))
    }
}

/// What a membership task does to a network.
#[derive(Clone, Copy)]
enum Change {
    /// Leave the network if the daemon lists it, join it otherwise.
    Toggle,
    /// Leave (if listed) and drop the history row.
    Forget,
}

impl Change {
    fn verb(self) -> &'static str {
        match self {
            Change::Toggle => "toggle",
            Change::Forget => "forget",
        }
    }
}

impl ZeroTierGadget {
    /// Run the action of a result row, or take the message of a task.
    fn run(&mut self, command: Command) -> Cmd<Command> {
        match command {
            Command::OpenSettings => Cmd::open_settings(),

            // Copy is independent of the daemon, network list,
            // and history table, so it works even when auth isn't
            // configured (the user can still copy an id from a
            // synthetic-Join entry, for example).
            Command::CopyId(network_id) => {
                match torchsnap_gadget_sdk::clipboard::write(
                    &[torchsnap_gadget_sdk::clipboard::ClipItem::text(&network_id)],
                    torchsnap_gadget_sdk::clipboard::WriteMarks::default(),
                ) {
                    Ok(()) => Cmd::dismiss(),
                    Err(e) => Cmd::fail(format!("Could not copy the network id: {e}")),
                }
            }

            Command::Toggle(network_id) => self.change_membership(network_id, Change::Toggle),
            Command::Forget(network_id) => self.change_membership(network_id, Change::Forget),

            Command::AuthChecked(state) => {
                self.runtime.auth_state = state;
                Cmd::rerun_query()
            }
            Command::Polled(listed) => self.store_poll(listed),
            Command::Changed(outcome) => {
                if let Err(failure) = outcome {
                    error!(reason = failure.to_string(); "Could not change the ZeroTier network: {failure}");
                }
                // The daemon's networks differ from the list now, so read
                // them again, and cancel the poll of before the change.
                let runtime = &mut self.runtime;
                runtime.networks.polling = false;
                runtime.networks.invalidate();
                poll_if_due(runtime).unwrap_or_default()
            }
        }
    }

    /// Keep the list a poll read. The launcher queries again only when
    /// the user can see a difference.
    fn store_poll(&mut self, listed: Result<Vec<Network>, PollFailure>) -> Cmd<Command> {
        if let Ok(networks) = &listed {
            // Capture each network's name for the history while the
            // daemon lists it: `upsert_observed` keeps a name once it has
            // one, so seeing every poll is safe, and polls come at most
            // once a second.
            let db = history::connection();
            for network in networks {
                let _ = history::upsert_observed(&db, &network.id, &network.name);
            }
        }
        // A daemon that stopped, or a token it takes no longer, is news only
        // after a good check: any other state has its own entry and retry.
        let lost = match &listed {
            Err(failure) if self.runtime.auth_state == AuthState::Validated => failure.auth_state,
            _ => None,
        };
        if let Some(state) = lost {
            self.runtime.auth_state = state;
            // The poll was an attempt as well, so the entry stays until the
            // next retry is due.
            self.runtime.last_auth_attempt = Some(Instant::now());
        }
        let list = &mut self.runtime.networks;
        list.polling = false;
        list.expired = false;
        let changed =
            lost.is_some() || list.latest.as_ref().map(|(_, known)| known) != Some(&listed);
        list.latest = Some((Instant::now(), listed));
        if changed {
            Cmd::rerun_query()
        } else {
            Cmd::none()
        }
    }

    /// Start the task that joins, leaves or forgets `network_id`. The
    /// launcher closes at once; a failure reaches the console through
    /// the task's `Changed` message.
    fn change_membership(&mut self, network_id: String, change: Change) -> Cmd<Command> {
        let runtime = &mut self.runtime;
        let Some(client) = runtime.client.clone() else {
            return Cmd::fail("Could not change the network: no ZeroTier token is configured");
        };
        // A poll that started before the change would deliver the old
        // state as if it were new.
        runtime.networks.polling = false;
        runtime.networks.invalidate();
        let key = format!("{}:{network_id}", change.verb());
        let work = Cmd::task(key, async move {
            Command::Changed(apply_change(client, &network_id, change).await)
        });
        Cmd::batch([Cmd::dismiss(), Cmd::cancel(POLL_TASK), work])
    }
}

/// Change one network's membership. The daemon's own list, read now,
/// says whether the network is joined, so the choice between joining
/// and leaving is made when the action runs and not when its row was
/// built. A list that cannot be read counts as empty.
async fn apply_change(client: Client, network_id: &str, change: Change) -> Result<(), String> {
    let live = client.list_networks().await.unwrap_or_default();
    let joined = live.iter().any(|n| n.id.eq_ignore_ascii_case(network_id));
    let db = history::connection();
    let outcome = match change {
        Change::Toggle if joined => actions::disconnect(&client, network_id).await,
        Change::Toggle => {
            let name_hint = lookup_name_hint(&live, network_id);
            actions::connect(&client, &db, network_id, &name_hint).await
        }
        Change::Forget => actions::forget(&client, &db, network_id, joined).await,
    };
    let step = match change {
        Change::Toggle => "join or leave",
        Change::Forget => "forget",
    };
    outcome.map_err(|failure| format!("{step} {network_id}: {failure}"))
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
/// [`query::addresses_zerotier`]) so unrelated queries stay
/// clean. Token problems link to the settings panel where the
/// token is pasted. A stopped daemon is informational only:
/// nothing in Torchsnap can start it, and `query()` retries
/// on its own once it runs.
fn failure_entry(
    runtime: &Runtime,
    intent: &Intent,
    known: &[NetworkRow],
) -> Option<Scored<Command>> {
    // Enter opens the settings; the entry has nothing else to do,
    // so the `open_settings` slot stays empty.
    let (title, opens_settings) = match runtime.auth_state {
        AuthState::Validated | AuthState::Checking => return None,
        AuthState::Unconfigured => ("ZeroTier token not configured", true),
        AuthState::Rejected => ("ZeroTier authentication failed", true),
        AuthState::DaemonUnreachable => ("ZeroTier daemon not running", false),
    };
    if !query::addresses_zerotier(intent, known) {
        return None;
    }
    let row =
        ui::item(format!("failure:{title}"), title).icon(Icon::Hero("exclamation-triangle".into()));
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

// Bundled ZeroTier brand glyph in `assets/icon.svg`, a path inside this
// gadget's package. The SVG itself is a CC0 derivative, see
// `assets/ATTRIBUTIONS.md`.
fn network_icon() -> Icon {
    Icon::Asset("assets/icon.svg".into())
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

    // The highlights point into the cleaned name, which leads the
    // title, so they are the title's own.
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

/// The networks of the last poll. A failed or missing list is empty.
fn current_live_state(runtime: &Runtime) -> Vec<Network> {
    match &runtime.networks.latest {
        Some((_, Ok(networks))) => networks.clone(),
        _ => Vec::new(),
    }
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

/// The name a network is joined under: the one the daemon lists, else
/// the one the history remembers, else none.
fn lookup_name_hint(live: &[Network], id: &str) -> String {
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
// Tests
// =========================================================

#[cfg(test)]
mod tests;
