// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Awake gadget entry point.
//!
//! Surfaces keep-awake control through the launcher: the
//! gadget answers keyword queries such as "awake" and
//! "amphetamine" and lets the user start or stop a session
//! that prevents the system from sleeping.
//!
//! Sessions are controlled through a pluggable keep-awake
//! backend so the mechanism stays decoupled from the launcher
//! surface. The only backend today drives Amphetamine.app on
//! macOS through AppleScript. On other platforms, or when
//! Amphetamine is not installed, the gadget stays silent and
//! contributes no launcher entries. Backend availability is
//! probed once when the gadget is enabled.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

mod backend;
mod query;

use backend::{KeepAwakeBackend, SessionKind, SessionRequest, SessionStatus, select_backend};
use query::{Query, StartRequest};

/// How long a status answer counts as current. A search after that
/// still shows it, and starts a probe for the next one.
const AWAKE_CACHE_TTL: Duration = Duration::from_secs(15);

/// The task key of the status probe. Actions cancel the task under it.
const PROBE_TASK: &str = "status";

/// The gadget's value: the backend the probe at start selected and what
/// is known about the session.
struct AwakeGadget {
    /// The selected keep-awake backend, or `None` when no supported
    /// mechanism is available on this host (non-macOS, or Amphetamine
    /// not installed). A `None` backend makes the gadget silent:
    /// `query` contributes nothing. Shared so a task owns its handle.
    backend: Option<Rc<dyn KeepAwakeBackend>>,
    /// `query` takes `&self` and still starts probes and reads the
    /// answer of the last one, so the status sits in a `RefCell`.
    probe: RefCell<Probe>,
}

/// The last status answer and whether another probe is under way.
#[derive(Default)]
struct Probe {
    /// The answer of the last probe and when it arrived, or `None` before
    /// the first answer and after an action changed the session. The
    /// slot keeps the full `Result` so `query` renders a backend error
    /// as an error entry.
    status: Option<(Instant, Result<SessionStatus, String>)>,
    /// A probe task runs. `query` runs on every keystroke and starting
    /// a task under the key of a running one would restart its command,
    /// so it starts none while this is set.
    running: bool,
}

impl AwakeGadget {
    fn new(backend: Option<Rc<dyn KeepAwakeBackend>>) -> Self {
        Self {
            backend,
            probe: RefCell::new(Probe::default()),
        }
    }
}

define_gadget!(AwakeGadget);

// =========================================================
// Command
//
// The primary action of each entry carries this operation as
// its command: `query` attaches it, `update` receives it
// back and drives the backend accordingly.
// =========================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Op {
    Start {
        minutes: Option<u32>,
        display_sleep_allowed: bool,
    },
    Stop,
    /// The message of the status probe task: what the backend reported.
    Probed(Result<SessionStatus, String>),
}

// =========================================================
// Entry model
// =========================================================

/// Base score for every awake entry. Sits between zerotier's
/// Connected tier (750) and its known-only tier (250); bang
/// launches pin to 1000, and host frecency stacks on top of this
/// base, so a frequently-used awake entry rises without
/// out-shouting a live network match.
const BASE_SCORE: u32 = 500;

/// Stable entry ids the host tracks for frecency. One id per
/// entry *shape* rather than per query, so repeated starts share
/// history regardless of the exact duration typed.
const ID_START: &str = "awake:start";
const ID_STOP: &str = "awake:stop";
const ID_ERROR: &str = "awake:error";

/// Subtitle shown when the keyword matched but the arguments did
/// not parse — a syntax reminder in place of the status line.
const HINT_SUBTITLE: &str = r#"Type a duration: "awake 30m", "awake 2h display""#;

/// The pure description of one launcher entry, produced without
/// touching any host type so the title / subtitle / action logic
/// is unit-testable in isolation. [`spec_to_entry`] maps it onto
/// a scored row.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EntrySpec {
    /// One of the stable `awake:*` ids.
    id: &'static str,
    title: String,
    subtitle: String,
    /// `Some((label, op))` for an actionable entry. `None` for
    /// the error entry, which carries no action and no payload so
    /// the UI cannot execute it.
    action: Option<(String, Op)>,
}

// =========================================================
// Pure entry construction
//
// Everything below produces `EntrySpec`s from a status probe and
// a parsed query. No host imports appear here.
// =========================================================

/// Render a whole-minute duration as natural words: `30 minutes`,
/// `1 hour`, `1 hour 30 minutes`, `2 hours`, `1 minute`.
fn duration_words(minutes: u32) -> String {
    let hours = minutes / 60;
    let mins = minutes % 60;
    let mut parts: Vec<String> = Vec::new();
    if hours > 0 {
        let unit = if hours == 1 { "hour" } else { "hours" };
        parts.push(format!("{hours} {unit}"));
    }
    if mins > 0 {
        let unit = if mins == 1 { "minute" } else { "minutes" };
        parts.push(format!("{mins} {unit}"));
    }
    parts.join(" ")
}

/// Render seconds remaining as a compact badge: `1h 28m`, `1h`,
/// `1m`. Anything under a minute rounds down to `<1m` rather than
/// implying a precision the countdown does not warrant.
fn remaining_words(secs: u32) -> String {
    if secs < 60 {
        return "<1m".to_string();
    }
    let total_minutes = secs / 60;
    let hours = total_minutes / 60;
    let mins = total_minutes % 60;
    let mut parts: Vec<String> = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if mins > 0 {
        parts.push(format!("{mins}m"));
    }
    parts.join(" ")
}

/// The descriptor tail for an active session: the part after the
/// leading `Active · ` / `Replaces: ` framing, and before the
/// display-sleep suffix.
fn descriptor_tail(kind: SessionKind) -> String {
    match kind {
        SessionKind::Timed { remaining_secs } => {
            format!("{} remaining", remaining_words(remaining_secs))
        }
        SessionKind::Infinite => "infinite session".to_string(),
        SessionKind::External => "managed by Amphetamine — may restart via Trigger".to_string(),
    }
}

/// The `Active · …` subtitle describing the running session,
/// appending the display-sleep note when the session permits the
/// display to sleep.
fn active_descriptor(kind: SessionKind, display_sleep_allowed: bool) -> String {
    let mut descriptor = format!("Active · {}", descriptor_tail(kind));
    if display_sleep_allowed {
        descriptor.push_str(" · display may sleep");
    }
    descriptor
}

/// The `Replaces: …` subtitle for a restart entry, describing the
/// session the start would replace.
fn replaces_descriptor(kind: SessionKind, display_sleep_allowed: bool) -> String {
    let mut descriptor = format!("Replaces: {}", descriptor_tail(kind));
    if display_sleep_allowed {
        descriptor.push_str(" · display may sleep");
    }
    descriptor
}

/// The title for a start / restart request, timed or infinite.
fn start_title(minutes: Option<u32>) -> String {
    match minutes {
        Some(minutes) => format!("Keep Mac awake for {}", duration_words(minutes)),
        None => "Keep Mac awake".to_string(),
    }
}

/// The status / toggle entry a bare keyword produces for the
/// current status. `Query::Status` uses this verbatim;
/// `Query::Hint` reuses it and swaps in the syntax hint subtitle.
fn status_spec(status: &SessionStatus) -> EntrySpec {
    match status {
        SessionStatus::Inactive | SessionStatus::AppNotRunning => EntrySpec {
            id: ID_START,
            title: "Keep Mac awake".to_string(),
            subtitle: "No active session · starts an infinite session".to_string(),
            action: Some((
                "Start".to_string(),
                Op::Start {
                    minutes: None,
                    display_sleep_allowed: false,
                },
            )),
        },
        SessionStatus::Active {
            kind,
            display_sleep_allowed,
        } => EntrySpec {
            id: ID_STOP,
            title: "End keep-awake session".to_string(),
            subtitle: active_descriptor(*kind, *display_sleep_allowed),
            action: Some(("End session".to_string(), Op::Stop)),
        },
    }
}

/// The entry for a well-formed start request. When a session is
/// already running the start becomes a restart, replacing it.
fn start_spec(status: &SessionStatus, req: &StartRequest) -> EntrySpec {
    let title = start_title(req.minutes);
    let op = Op::Start {
        minutes: req.minutes,
        display_sleep_allowed: req.display_sleep_allowed,
    };
    match status {
        SessionStatus::Inactive | SessionStatus::AppNotRunning => {
            let mut subtitle = match req.minutes {
                Some(_) => "Starts a new session".to_string(),
                None => "Starts an infinite session".to_string(),
            };
            if req.display_sleep_allowed {
                subtitle.push_str(" · display may sleep");
            }
            EntrySpec {
                id: ID_START,
                title,
                subtitle,
                action: Some(("Start".to_string(), op)),
            }
        }
        SessionStatus::Active {
            kind,
            display_sleep_allowed,
        } => EntrySpec {
            id: ID_START,
            title: format!("Restart: {title}"),
            // The display-sleep note reflects the session being
            // replaced, not the incoming request.
            subtitle: replaces_descriptor(*kind, *display_sleep_allowed),
            action: Some(("Start".to_string(), op)),
        },
    }
}

/// Build the single entry for a matched query. `parsed` is never
/// `Query::NoMatch`: `query()` short-circuits that to
/// `QueryResponse::nothing()` before reaching here.
///
/// A backend error overrides every parsed case with a
/// non-actionable error entry so the failure is visible but
/// cannot be executed.
fn build_spec(status: &Result<SessionStatus, String>, parsed: &Query) -> EntrySpec {
    let status = match status {
        Ok(status) => status,
        Err(message) => {
            return EntrySpec {
                id: ID_ERROR,
                title: "Amphetamine error".to_string(),
                subtitle: message.clone(),
                action: None,
            };
        }
    };

    match parsed {
        Query::NoMatch => unreachable!("NoMatch is filtered out before build_spec"),
        Query::Status => status_spec(status),
        Query::Hint => {
            let mut spec = status_spec(status);
            spec.subtitle = HINT_SUBTITLE.to_string();
            spec
        }
        Query::Start(req) => start_spec(status, req),
    }
}

// =========================================================
// Host-type mapping
// =========================================================

/// The fallback icon for entries with no real application to
/// point at: the error entry, and any entry the backend does not
/// supply its own icon for.
fn default_icon() -> Icon {
    Icon::HeroIcon("bolt".to_string())
}

/// Choose the icon for the entry `query()` is about to build.
/// A backend error overrides `backend_icon` with the default:
/// the error entry does not represent the backend's application,
/// so it never shows that application's icon. Otherwise the
/// backend's icon wins, falling back to the default when the
/// backend does not supply one.
fn resolve_icon(status: &Result<SessionStatus, String>, backend_icon: Option<Icon>) -> Icon {
    match status {
        Err(_) => default_icon(),
        Ok(_) => backend_icon.unwrap_or_else(default_icon),
    }
}

/// Map the pure [`EntrySpec`] onto a scored row, carrying the
/// caller-chosen `icon`. Kept a pure mapper: the backend-dependent
/// icon choice lives in `query()`.
fn spec_to_entry(spec: EntrySpec, icon: Icon) -> Scored<Op> {
    let row = ui::item(spec.id, spec.title)
        .subtitle(spec.subtitle)
        .icon(icon);
    match spec.action {
        Some((label, op)) => row.primary(label, op),
        None => row,
    }
    .scored(BASE_SCORE)
}

// =========================================================
// Search
// =========================================================

// Query-only gadget: it keeps no catalog entries, so it stays out of
// the always-on result list.
impl Gadget for AwakeGadget {
    type Msg = Op;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Op>), String> {
        // Selection failure is not an error: a host without a
        // supported backend simply runs the gadget silently.
        Ok((AwakeGadget::new(select_backend()), Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Op>) -> Cmd<Op> {
        let GadgetEvent::Msg(op) = event else {
            return Cmd::none();
        };
        let backend = self.backend.clone();

        // The launcher closes at once; the script runs in a task, so a
        // failure can only reach the console, as the warn record the
        // task's key names.
        let work = match op {
            Op::Probed(status) => return self.store_probe(status),
            Op::Start {
                minutes,
                display_sleep_allowed,
            } => {
                let Some(backend) = backend else {
                    return backend_missing();
                };
                let request = SessionRequest {
                    minutes,
                    display_sleep_allowed,
                };
                Cmd::run("start", async move { backend.start(request).await })
            }
            Op::Stop => {
                let Some(backend) = backend else {
                    return backend_missing();
                };
                Cmd::run("stop", async move { backend.stop().await })
            }
        };

        // The session is about to change, so neither the cached status
        // nor a probe that is still reading the old one is worth
        // keeping. The next query probes again.
        let probe = self.probe.get_mut();
        probe.status = None;
        probe.running = false;
        Cmd::batch([Cmd::dismiss(), Cmd::cancel(PROBE_TASK), work])
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Op>, Cmd<Op>) {
        let query = request.query.as_str();
        let parsed = query::parse(query);
        if matches!(parsed, Query::NoMatch) {
            return (QueryResponse::nothing(), Cmd::none());
        }

        // No backend means the gadget stays silent even for a
        // matched keyword: an uninstalled or non-macOS host
        // hides the surface rather than advertising a control
        // it cannot honour.
        let Some(backend) = self.backend.as_ref() else {
            return (QueryResponse::nothing(), Cmd::none());
        };

        let mut probe = self.probe.borrow_mut();
        let stale = probe
            .status
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= AWAKE_CACHE_TTL);
        let cmd = if stale && !probe.running {
            probe.running = true;
            probe_status(Rc::clone(backend))
        } else {
            Cmd::none()
        };

        // Without an answer yet the gadget shows nothing rather than a
        // guess; `Op::Probed` asks for a new query when the answer is in.
        let Some((_, status)) = probe.status.as_ref() else {
            return (QueryResponse::nothing(), cmd);
        };
        let icon = resolve_icon(status, backend.entry_icon());
        let entry = spec_to_entry(build_spec(status, &parsed), icon);
        (QueryResponse::results(vec![entry]), cmd)
    }
}

impl AwakeGadget {
    /// Keep the answer of a probe. The launcher queries again only when
    /// the user can see a difference.
    fn store_probe(&mut self, status: Result<SessionStatus, String>) -> Cmd<Op> {
        let probe = self.probe.get_mut();
        probe.running = false;
        let changed = probe.status.as_ref().map(|(_, known)| known) != Some(&status);
        probe.status = Some((Instant::now(), status));
        if changed {
            Cmd::rerun_query()
        } else {
            Cmd::none()
        }
    }
}

fn backend_missing() -> Cmd<Op> {
    Cmd::show_message("keep-awake backend not available")
}

/// The task that reads the session's status from `backend`.
fn probe_status(backend: Rc<dyn KeepAwakeBackend>) -> Cmd<Op> {
    Cmd::task(
        PROBE_TASK,
        async move { Op::Probed(backend.status().await) },
    )
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests;
