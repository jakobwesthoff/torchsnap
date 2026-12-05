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
    /// `search` contributes nothing. Shared so a task owns its handle.
    backend: Option<Rc<dyn KeepAwakeBackend>>,
    /// `search` takes `&self` and still starts probes and reads the
    /// answer of the last one, so the status sits in a `RefCell`.
    probe: RefCell<Probe>,
}

/// The last status answer and whether another probe is under way.
#[derive(Default)]
struct Probe {
    /// The answer of the last probe and when it arrived, or `None` before
    /// the first answer and after an action changed the session. The
    /// slot keeps the full `Result` so `search` renders a backend error
    /// as an error entry.
    status: Option<(Instant, Result<SessionStatus, String>)>,
    /// A probe task runs. `search` runs on every keystroke and starting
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
// its command: `search` attaches it, `update` receives it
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
/// `Query::NoMatch`: `search()` short-circuits that to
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

/// Choose the icon for the entry `search()` is about to build.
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
/// icon choice lives in `search()`.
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
        // keeping. The next search probes again.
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
        // guess; `Op::Probed` asks for a new search when the answer is in.
        let Some((_, status)) = probe.status.as_ref() else {
            return (QueryResponse::nothing(), cmd);
        };
        let icon = resolve_icon(status, backend.entry_icon());
        let entry = spec_to_entry(build_spec(status, &parsed), icon);
        (QueryResponse::results(vec![entry]), cmd)
    }
}

impl AwakeGadget {
    /// Keep the answer of a probe. The launcher searches again only when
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
mod tests {
    use super::*;

    // ----- the gadget against the fakes ----------------------

    use torchsnap_gadget_sdk::testing::{self, Fakes};
    use torchsnap_gadget_sdk::torchsnap::host::platform::{Arch, Os};

    const PLIST: &str = "/Applications/Amphetamine.app/Contents/Info.plist";

    fn start_on(os: Os, amphetamine_installed: bool) -> testing::TestGadget<AwakeGadget> {
        testing::start_with::<AwakeGadget>(|fakes| {
            fakes.set_platform(os, Arch::Aarch64);
            if amphetamine_installed {
                fakes.put_file(PLIST, b"<plist/>");
            }
        })
        .expect("awake starts on any host")
    }

    fn has_backend(gadget: &mut testing::TestGadget<AwakeGadget>) -> bool {
        testing::with_gadget(gadget, |awake| awake.backend.is_some())
    }

    fn error_records() -> usize {
        Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error))
            .count()
    }

    #[test]
    fn only_macos_with_amphetamine_installed_selects_a_backend() {
        assert!(has_backend(&mut start_on(Os::Macos, true)));
        assert!(!has_backend(&mut start_on(Os::Macos, false)));
        assert!(!has_backend(&mut start_on(Os::Linux, false)));
        assert!(
            !has_backend(&mut start_on(Os::Linux, true)),
            "the plist alone does not make another platform supported"
        );
    }

    #[test]
    fn without_a_backend_the_gadget_stays_silent_for_its_keywords() {
        let gadget = start_on(Os::Macos, false);
        assert!(testing::query(&gadget, "awake").0.is_nothing());
    }

    #[test]
    fn a_query_that_is_no_keyword_takes_no_part() {
        let gadget = start_on(Os::Macos, true);
        assert!(testing::query(&gadget, "weather").0.is_nothing());
    }

    // ----- the status probe as a task ------------------------

    use torchsnap_gadget_sdk::StartError;
    use torchsnap_gadget_sdk::command::{CommandError, CommandResult};
    use torchsnap_gadget_sdk::testing::RequestKind;

    fn osascript_output(stdout: &str) -> Result<CommandResult, CommandError> {
        Ok(CommandResult {
            exit_code: Some(0),
            signal: None,
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
            output_incomplete: false,
            props: Vec::new(),
        })
    }

    fn failed_osascript(stderr: &str) -> Result<CommandResult, CommandError> {
        Ok(CommandResult {
            exit_code: Some(1),
            signal: None,
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
            output_incomplete: false,
            props: Vec::new(),
        })
    }

    /// The script of the `index`-th request the gadget started.
    fn script_of(index: usize) -> String {
        match &Fakes::current().started_requests()[index].1 {
            testing::StartedRequest::Command { binary, options } => {
                assert_eq!(binary, "osascript");
                assert_eq!(options.args[0], "-e");
                options.args[1].clone()
            }
            other => panic!("expected a command, got {other:?}"),
        }
    }

    fn warnings() -> Vec<String> {
        Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Warn))
            .map(|record| record.message)
            .collect()
    }

    fn row_keys(gadget: &testing::TestGadget<AwakeGadget>, query: &str) -> Vec<String> {
        testing::query(gadget, query)
            .0
            .rows()
            .iter()
            .map(|row| row.item.key().to_owned())
            .collect()
    }

    /// A gadget whose first probe is answered with `stdout`.
    fn probed(stdout: &str) -> testing::TestGadget<AwakeGadget> {
        let mut gadget = start_on(Os::Macos, true);
        let _ = row_keys(&gadget, "awake");
        let cmd = testing::answer_command(&mut gadget, 0, osascript_output(stdout));
        assert_eq!(cmd.effects(), [Effect::RerunQuery]);
        gadget
    }

    /// Make the cached status `by` older than it is.
    fn age_status(gadget: &mut testing::TestGadget<AwakeGadget>, by: Duration) {
        testing::with_gadget(gadget, |awake| {
            let mut probe = awake.probe.borrow_mut();
            let (fetched_at, _) = probe.status.as_mut().expect("a status was probed");
            *fetched_at = fetched_at
                .checked_sub(by)
                .expect("the clock has run for longer than the age");
        });
    }

    #[test]
    fn a_first_search_shows_nothing_and_starts_the_status_probe() {
        let gadget = start_on(Os::Macos, true);

        assert!(row_keys(&gadget, "awake").is_empty());

        let waiting = testing::pending();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].kind, RequestKind::Command);
        assert_eq!(waiting[0].target, "osascript");
        assert_eq!(script_of(0), backend::STATUS_SCRIPT);
    }

    #[test]
    fn a_search_while_the_probe_runs_starts_no_second_one() {
        let gadget = start_on(Os::Macos, true);
        let _ = row_keys(&gadget, "awake");
        let _ = row_keys(&gadget, "awake 30m");

        assert_eq!(testing::pending().len(), 1);
        assert!(Fakes::current().cancelled_requests().is_empty());
    }

    #[test]
    fn the_answer_of_the_probe_shows_the_row_and_asks_for_a_new_search() {
        let gadget = probed("false|-3|false");

        assert_eq!(row_keys(&gadget, "awake"), [ID_START]);
        assert!(testing::pending().is_empty(), "the status is fresh");
    }

    #[test]
    fn a_query_that_is_no_keyword_starts_no_probe() {
        let gadget = start_on(Os::Macos, true);
        let _ = row_keys(&gadget, "weather");
        assert!(testing::pending().is_empty());
    }

    #[test]
    fn a_status_the_probe_cannot_read_shows_the_error_entry() {
        let mut gadget = start_on(Os::Macos, true);
        let _ = row_keys(&gadget, "awake");

        let cmd = testing::answer_command(
            &mut gadget,
            0,
            Err(CommandError::SpawnFailed("no osascript".into())),
        );

        assert_eq!(cmd.effects(), [Effect::RerunQuery]);
        let (response, _) = testing::query(&gadget, "awake");
        assert_eq!(response.rows().len(), 1);
        assert_eq!(response.rows()[0].item.key(), ID_ERROR);
        assert!(response.rows()[0].item.actions().primary.is_none());
    }

    #[test]
    fn a_stale_status_stays_on_screen_while_a_new_probe_runs() {
        let mut gadget = probed("false|-3|false");
        age_status(&mut gadget, AWAKE_CACHE_TTL);

        assert_eq!(row_keys(&gadget, "awake"), [ID_START]);

        assert_eq!(testing::pending().len(), 1);
        assert_eq!(script_of(1), backend::STATUS_SCRIPT);
    }

    #[test]
    fn a_status_younger_than_the_ttl_starts_no_probe() {
        let mut gadget = probed("false|-3|false");
        age_status(&mut gadget, AWAKE_CACHE_TTL - Duration::from_secs(1));

        let _ = row_keys(&gadget, "awake");

        assert!(testing::pending().is_empty());
    }

    #[test]
    fn a_refreshed_status_that_differs_asks_for_a_new_search_and_one_that_does_not_does_not() {
        let mut gadget = probed("false|-3|false");
        age_status(&mut gadget, AWAKE_CACHE_TTL);
        let _ = row_keys(&gadget, "awake");
        let same = testing::answer_command(&mut gadget, 0, osascript_output("false|-3|false"));
        assert!(same.effects().is_empty());

        age_status(&mut gadget, AWAKE_CACHE_TTL);
        let _ = row_keys(&gadget, "awake");
        let changed = testing::answer_command(&mut gadget, 0, osascript_output("true|0|false"));

        assert_eq!(changed.effects(), [Effect::RerunQuery]);
        assert_eq!(row_keys(&gadget, "awake"), [ID_STOP]);
    }

    #[test]
    fn a_probe_that_ends_in_a_failed_command_shows_the_error_entry() {
        let mut gadget = start_on(Os::Macos, true);
        let _ = row_keys(&gadget, "awake");

        let _ = testing::answer_command(
            &mut gadget,
            0,
            Err(CommandError::SpawnFailed("no such program".into())),
        );

        assert_eq!(row_keys(&gadget, "awake"), [ID_ERROR]);
    }

    // ----- actions as tasks -----------------------------------

    #[test]
    fn starting_a_session_dismisses_at_once_and_runs_the_script_in_a_task() {
        let mut gadget = probed("false|-3|false");

        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Op::Start {
                minutes: Some(30),
                display_sleep_allowed: false,
            }),
        );

        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::pending().len(), 1);
        assert_eq!(script_of(1), backend::start_script(Some(30), false));
        let finished = testing::answer_command(&mut gadget, 0, osascript_output(""));
        assert!(finished.effects().is_empty());
        assert!(warnings().is_empty());
    }

    #[test]
    fn ending_a_session_runs_the_stop_script() {
        let mut gadget = probed("true|0|false");

        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(script_of(1), backend::STOP_SCRIPT);
    }

    #[test]
    fn a_failing_start_is_a_warn_record_naming_the_task_and_the_reason() {
        let mut gadget = probed("false|-3|false");
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Op::Start {
                minutes: None,
                display_sleep_allowed: false,
            }),
        );

        let _ = testing::answer_command(&mut gadget, 0, failed_osascript("not authorised"));

        let warned = warnings();
        assert!(
            warned
                .iter()
                .any(|m| m.contains("start") && m.contains("not authorised")),
            "{warned:?}"
        );
    }

    #[test]
    fn a_failing_stop_is_a_warn_record_naming_the_task() {
        let mut gadget = probed("true|0|false");
        let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

        let _ = testing::answer_command(
            &mut gadget,
            0,
            Err(CommandError::SpawnFailed("no osascript".into())),
        );

        let warned = warnings();
        assert!(
            warned
                .iter()
                .any(|m| m.contains("stop") && m.contains("could not launch osascript")),
            "{warned:?}"
        );
    }

    #[test]
    fn an_action_the_host_cannot_start_warns_with_the_reason_it_gives() {
        let mut gadget = probed("true|0|false");
        Fakes::current().refuse_next_start(RequestKind::Command, StartError::Busy("full".into()));

        let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

        let warned = warnings();
        assert!(
            warned.iter().any(|m| m.contains("stop")
                && m.contains("could not start osascript: the host is busy: full")),
            "{warned:?}"
        );
        assert!(testing::pending().is_empty(), "nothing was started");
    }

    #[test]
    fn an_action_forgets_the_status_so_the_next_search_probes_again() {
        let mut gadget = probed("false|-3|false");
        let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));
        let _ = testing::answer_command(&mut gadget, 0, osascript_output(""));

        assert!(row_keys(&gadget, "awake").is_empty());

        assert_eq!(testing::pending().len(), 1);
        assert_eq!(script_of(2), backend::STATUS_SCRIPT);
    }

    #[test]
    fn an_action_cancels_a_probe_that_still_runs() {
        let mut gadget = start_on(Os::Macos, true);
        let _ = row_keys(&gadget, "awake");
        let probe = testing::pending()[0].id;

        let _ = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));

        assert_eq!(Fakes::current().cancelled_requests(), [probe]);
        assert!(row_keys(&gadget, "awake").is_empty());
        assert_eq!(
            testing::pending().len(),
            2,
            "the stop script and a new probe wait"
        );
    }

    #[test]
    fn without_a_backend_an_action_fails_with_that_message_and_no_record_of_its_own() {
        let mut gadget = start_on(Os::Linux, false);
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Op::Stop));
        assert_eq!(
            cmd.effects(),
            [Effect::ShowMessage(
                "keep-awake backend not available".into()
            )]
        );
        assert_eq!(error_records(), 0);
        assert!(testing::pending().is_empty());
    }

    #[test]
    fn a_probe_message_survives_the_json_the_host_carries_it_in() {
        for status in [
            Ok(SessionStatus::Inactive),
            Ok(SessionStatus::AppNotRunning),
            Ok(SessionStatus::Active {
                kind: SessionKind::Timed { remaining_secs: 90 },
                display_sleep_allowed: true,
            }),
            Ok(SessionStatus::Active {
                kind: SessionKind::External,
                display_sleep_allowed: false,
            }),
            Err("boom".to_owned()),
        ] {
            let op = Op::Probed(status);
            let text = serde_json::to_string(&op).expect("encodes");
            let back: Op = serde_json::from_str(&text).expect("decodes");
            assert_eq!(back, op);
        }
    }

    // ----- construction helpers ------------------------------

    fn timed(remaining_secs: u32, display: bool) -> Result<SessionStatus, String> {
        Ok(SessionStatus::Active {
            kind: SessionKind::Timed { remaining_secs },
            display_sleep_allowed: display,
        })
    }

    fn infinite(display: bool) -> Result<SessionStatus, String> {
        Ok(SessionStatus::Active {
            kind: SessionKind::Infinite,
            display_sleep_allowed: display,
        })
    }

    fn external(display: bool) -> Result<SessionStatus, String> {
        Ok(SessionStatus::Active {
            kind: SessionKind::External,
            display_sleep_allowed: display,
        })
    }

    fn inactive() -> Result<SessionStatus, String> {
        Ok(SessionStatus::Inactive)
    }

    fn app_not_running() -> Result<SessionStatus, String> {
        Ok(SessionStatus::AppNotRunning)
    }

    fn start_query(minutes: Option<u32>, display: bool) -> Query {
        Query::Start(StartRequest {
            minutes,
            display_sleep_allowed: display,
        })
    }

    fn start_action(minutes: Option<u32>, display: bool) -> Option<(String, Op)> {
        Some((
            "Start".to_string(),
            Op::Start {
                minutes,
                display_sleep_allowed: display,
            },
        ))
    }

    // ----- Status × status -----------------------------------

    #[test]
    fn status_inactive_offers_infinite_start() {
        let spec = build_spec(&inactive(), &Query::Status);
        assert_eq!(spec.id, ID_START);
        assert_eq!(spec.title, "Keep Mac awake");
        assert_eq!(
            spec.subtitle,
            "No active session · starts an infinite session"
        );
        assert_eq!(spec.action, start_action(None, false));
    }

    #[test]
    fn status_app_not_running_offers_infinite_start() {
        let spec = build_spec(&app_not_running(), &Query::Status);
        assert_eq!(spec.id, ID_START);
        assert_eq!(spec.title, "Keep Mac awake");
        assert_eq!(
            spec.subtitle,
            "No active session · starts an infinite session"
        );
        assert_eq!(spec.action, start_action(None, false));
    }

    #[test]
    fn status_active_timed_offers_stop() {
        let spec = build_spec(&timed(5281, false), &Query::Status);
        assert_eq!(spec.id, ID_STOP);
        assert_eq!(spec.title, "End keep-awake session");
        assert_eq!(spec.subtitle, "Active · 1h 28m remaining");
        assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
    }

    #[test]
    fn status_active_infinite_offers_stop() {
        let spec = build_spec(&infinite(false), &Query::Status);
        assert_eq!(spec.id, ID_STOP);
        assert_eq!(spec.title, "End keep-awake session");
        assert_eq!(spec.subtitle, "Active · infinite session");
        assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
    }

    #[test]
    fn status_active_external_offers_stop() {
        let spec = build_spec(&external(false), &Query::Status);
        assert_eq!(spec.id, ID_STOP);
        assert_eq!(spec.title, "End keep-awake session");
        assert_eq!(
            spec.subtitle,
            "Active · managed by Amphetamine — may restart via Trigger"
        );
        assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
    }

    #[test]
    fn status_active_timed_display_allowed_appends_display_note() {
        let spec = build_spec(&timed(5281, true), &Query::Status);
        assert_eq!(
            spec.subtitle,
            "Active · 1h 28m remaining · display may sleep"
        );
    }

    // ----- Start × Inactive ----------------------------------

    #[test]
    fn start_timed_inactive() {
        let spec = build_spec(&inactive(), &start_query(Some(30), false));
        assert_eq!(spec.id, ID_START);
        assert_eq!(spec.title, "Keep Mac awake for 30 minutes");
        assert_eq!(spec.subtitle, "Starts a new session");
        assert_eq!(spec.action, start_action(Some(30), false));
    }

    #[test]
    fn start_timed_display_inactive() {
        let spec = build_spec(&inactive(), &start_query(Some(120), true));
        assert_eq!(spec.title, "Keep Mac awake for 2 hours");
        assert_eq!(spec.subtitle, "Starts a new session · display may sleep");
        assert_eq!(spec.action, start_action(Some(120), true));
    }

    #[test]
    fn start_infinite_inactive() {
        let spec = build_spec(&inactive(), &start_query(None, false));
        assert_eq!(spec.id, ID_START);
        assert_eq!(spec.title, "Keep Mac awake");
        assert_eq!(spec.subtitle, "Starts an infinite session");
        assert_eq!(spec.action, start_action(None, false));
    }

    #[test]
    fn start_infinite_display_inactive() {
        let spec = build_spec(&inactive(), &start_query(None, true));
        assert_eq!(spec.title, "Keep Mac awake");
        assert_eq!(
            spec.subtitle,
            "Starts an infinite session · display may sleep"
        );
        assert_eq!(spec.action, start_action(None, true));
    }

    // ----- Start × Active (restart) --------------------------

    #[test]
    fn start_timed_over_active_timed_is_restart() {
        let spec = build_spec(&timed(5281, false), &start_query(Some(30), false));
        assert_eq!(spec.id, ID_START);
        assert_eq!(spec.title, "Restart: Keep Mac awake for 30 minutes");
        assert_eq!(spec.subtitle, "Replaces: 1h 28m remaining");
        assert_eq!(spec.action, start_action(Some(30), false));
    }

    #[test]
    fn start_infinite_over_active_infinite_is_restart() {
        let spec = build_spec(&infinite(false), &start_query(None, false));
        assert_eq!(spec.title, "Restart: Keep Mac awake");
        assert_eq!(spec.subtitle, "Replaces: infinite session");
        assert_eq!(spec.action, start_action(None, false));
    }

    #[test]
    fn start_over_active_external_is_restart() {
        let spec = build_spec(&external(false), &start_query(Some(90), false));
        assert_eq!(spec.title, "Restart: Keep Mac awake for 1 hour 30 minutes");
        assert_eq!(
            spec.subtitle,
            "Replaces: managed by Amphetamine — may restart via Trigger"
        );
        assert_eq!(spec.action, start_action(Some(90), false));
    }

    #[test]
    fn restart_display_note_reflects_active_session_not_request() {
        // Request has display=false, but the running session has
        // display=true: the note comes from the session replaced.
        let spec = build_spec(&timed(5281, true), &start_query(Some(30), false));
        assert_eq!(
            spec.subtitle,
            "Replaces: 1h 28m remaining · display may sleep"
        );
        assert_eq!(spec.action, start_action(Some(30), false));
    }

    // ----- Hint × status -------------------------------------

    #[test]
    fn hint_inactive_keeps_start_shape_with_hint_subtitle() {
        let spec = build_spec(&inactive(), &Query::Hint);
        assert_eq!(spec.id, ID_START);
        assert_eq!(spec.title, "Keep Mac awake");
        assert_eq!(spec.subtitle, HINT_SUBTITLE);
        assert_eq!(spec.action, start_action(None, false));
    }

    #[test]
    fn hint_active_keeps_stop_shape_with_hint_subtitle() {
        let spec = build_spec(&infinite(false), &Query::Hint);
        assert_eq!(spec.id, ID_STOP);
        assert_eq!(spec.title, "End keep-awake session");
        assert_eq!(spec.subtitle, HINT_SUBTITLE);
        assert_eq!(spec.action, Some(("End session".to_string(), Op::Stop)));
    }

    // ----- Err × parsed --------------------------------------

    #[test]
    fn error_status_has_no_action() {
        let status: Result<SessionStatus, String> = Err("boom".to_string());
        let spec = build_spec(&status, &Query::Status);
        assert_eq!(spec.id, ID_ERROR);
        assert_eq!(spec.title, "Amphetamine error");
        assert_eq!(spec.subtitle, "boom");
        assert_eq!(spec.action, None);
    }

    #[test]
    fn error_start_has_no_action() {
        let status: Result<SessionStatus, String> = Err("boom".to_string());
        let spec = build_spec(&status, &start_query(Some(30), false));
        assert_eq!(spec.id, ID_ERROR);
        assert_eq!(spec.action, None);
    }

    #[test]
    fn error_hint_has_no_action() {
        let status: Result<SessionStatus, String> = Err("boom".to_string());
        let spec = build_spec(&status, &Query::Hint);
        assert_eq!(spec.id, ID_ERROR);
        assert_eq!(spec.action, None);
    }

    // ----- duration words ------------------------------------

    #[test]
    fn duration_words_formats() {
        assert_eq!(duration_words(30), "30 minutes");
        assert_eq!(duration_words(60), "1 hour");
        assert_eq!(duration_words(90), "1 hour 30 minutes");
        assert_eq!(duration_words(120), "2 hours");
        assert_eq!(duration_words(1), "1 minute");
        assert_eq!(duration_words(61), "1 hour 1 minute");
    }

    // ----- remaining words -----------------------------------

    #[test]
    fn remaining_words_formats() {
        assert_eq!(remaining_words(5281), "1h 28m");
        assert_eq!(remaining_words(119), "1m");
        assert_eq!(remaining_words(3600), "1h");
        assert_eq!(remaining_words(45), "<1m");
        assert_eq!(remaining_words(60), "1m");
    }

    // ----- Op serde round-trip -------------------------------

    #[test]
    fn op_round_trips_through_json() {
        for op in [
            Op::Start {
                minutes: Some(30),
                display_sleep_allowed: false,
            },
            Op::Start {
                minutes: None,
                display_sleep_allowed: true,
            },
            Op::Stop,
        ] {
            let encoded = serde_json::to_string(&op).expect("encode");
            let decoded: Op = serde_json::from_str(&encoded).expect("decode");
            assert_eq!(decoded, op);
        }
    }

    // ----- host-type mapping ---------------------------------

    /// A distinctive non-default icon, standing in for whatever a
    /// backend's `entry_icon()` returns, so tests can tell "the
    /// icon `spec_to_entry` was given" apart from "the default
    /// bolt icon" by construction rather than by value overlap.
    fn app_icon() -> Icon {
        Icon::AppIcon("com.if.Amphetamine".to_string())
    }

    fn assert_is_app_icon(icon: Option<&Icon>) {
        assert!(
            matches!(icon, Some(Icon::AppIcon(id)) if id == "com.if.Amphetamine"),
            "expected the icon passed to spec_to_entry, got {icon:?}"
        );
    }

    #[test]
    fn every_entry_shape_carries_base_score_and_the_icon_passed_in() {
        let specs = [
            build_spec(&inactive(), &Query::Status),
            build_spec(&infinite(false), &Query::Status),
            build_spec(&inactive(), &start_query(Some(30), false)),
            build_spec(&timed(5281, false), &start_query(None, false)),
            build_spec(&inactive(), &Query::Hint),
            build_spec(&Err("boom".to_string()), &Query::Status),
        ];
        for spec in specs {
            let entry = spec_to_entry(spec, app_icon());
            assert_eq!(entry.score, BASE_SCORE);
            assert_is_app_icon(entry.item.icon_ref());
        }
    }

    #[test]
    fn start_shaped_entries_use_start_id_and_carry_payload() {
        for spec in [
            build_spec(&inactive(), &Query::Status),
            build_spec(&inactive(), &start_query(Some(30), false)),
            build_spec(&timed(5281, false), &start_query(None, false)),
            build_spec(&inactive(), &Query::Hint),
        ] {
            let entry = spec_to_entry(spec, default_icon());
            assert_eq!(entry.item.key(), ID_START);
            let primary = entry
                .item
                .actions()
                .primary
                .as_ref()
                .expect("start command");
            assert!(matches!(primary.command, Op::Start { .. }));
            assert_eq!(entry.item.actions().iter().count(), 1);
        }
    }

    #[test]
    fn stop_shaped_entries_use_stop_id() {
        for spec in [
            build_spec(&infinite(false), &Query::Status),
            build_spec(&timed(5281, false), &Query::Hint),
        ] {
            let entry = spec_to_entry(spec, default_icon());
            assert_eq!(entry.item.key(), ID_STOP);
            let primary = entry.item.actions().primary.as_ref().expect("stop command");
            assert_eq!(primary.command, Op::Stop);
        }
    }

    #[test]
    fn error_entry_carries_no_action() {
        let entry = spec_to_entry(
            build_spec(&Err("boom".to_string()), &Query::Status),
            default_icon(),
        );
        assert_eq!(entry.item.key(), ID_ERROR);
        assert_eq!(entry.item.actions().iter().count(), 0);
    }

    // ----- resolve_icon ---------------------------------------

    #[test]
    fn resolve_icon_error_status_is_default_even_with_a_backend_icon() {
        let status: Result<SessionStatus, String> = Err("boom".to_string());
        assert!(matches!(resolve_icon(&status, None), Icon::HeroIcon(ref name) if name == "bolt"));
        assert!(matches!(
            resolve_icon(&status, Some(app_icon())),
            Icon::HeroIcon(ref name) if name == "bolt"
        ));
    }

    #[test]
    fn resolve_icon_ok_status_falls_back_to_default_without_a_backend_icon() {
        assert!(matches!(
            resolve_icon(&inactive(), None),
            Icon::HeroIcon(ref name) if name == "bolt"
        ));
    }

    #[test]
    fn resolve_icon_ok_status_uses_the_backend_icon_when_present() {
        assert!(matches!(
            resolve_icon(&inactive(), Some(app_icon())),
            Icon::AppIcon(ref id) if id == "com.if.Amphetamine"
        ));
    }
}
