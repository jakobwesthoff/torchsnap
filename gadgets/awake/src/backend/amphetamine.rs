// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Amphetamine.app keep-awake backend.
//!
//! Drives Amphetamine through `osascript`. Every piece of the
//! backend except the single `command::run` call is a pure
//! function: the AppleScript is a set of constants and one
//! builder ([`start_script`]), and interpreting the status
//! output is [`parse_status_output`]. The trait impl composes
//! these with the invocation so the moving parts stay
//! unit-testable without a live Amphetamine.
//!
//! The scripts double as the manifest's `command` permission:
//! the AppleScript shapes constrained in `manifest.toml` are
//! exactly the strings emitted here, verified by the
//! `manifest` consistency tests below. The constraints shape
//! the invocation surface as defense-in-depth (ADR 0040); they
//! are not a soundness boundary.

use std::time::Duration;

use torchsnap_gadget_sdk::command::{self, CommandError, CommandResult};
use torchsnap_gadget_sdk::{Icon, RequestError, StartError};

use super::{
    AMPHETAMINE_BUNDLE_ID, BackendFuture, KeepAwakeBackend, SessionKind, SessionRequest,
    SessionStatus,
};

// =========================================================
// Timeouts
// =========================================================

/// Timeout for the status probe. It runs as a task whenever a
/// search finds the cached status stale, so a hung Amphetamine must
/// not hold the task for long; Amphetamine answers a local Apple
/// event in milliseconds when it is running.
pub(crate) const STATUS_TIMEOUT: Duration = Duration::from_secs(5);

/// Timeout for start/stop. These are deliberate user actions,
/// so a generous window is fine; 60s is also the host's hard
/// ceiling on `command::run` (there is no unlimited timeout).
pub(crate) const ACTION_TIMEOUT: Duration = Duration::from_secs(60);

// =========================================================
// AppleScript
// =========================================================

/// Query the current session without launching Amphetamine.
///
/// The `application "Amphetamine" is running` guard is a plain
/// process check that does not start the app; only inside the
/// guard do we send Apple events (which would otherwise launch
/// it). The single returned line is either `not-running` or
/// `<active>|<remaining>|<displayAllowed>`, where `<active>`
/// and `<displayAllowed>` are `true`/`false` and `<remaining>`
/// is the session seconds remaining (see [`parse_status_output`]
/// for the sentinel encoding). Indentation is intentionally
/// omitted so the string carries no tab/space ambiguity across
/// the Rust constant and the manifest regex.
pub(crate) const STATUS_SCRIPT: &str = "\
if application \"Amphetamine\" is running then\n\
tell application \"Amphetamine\"\n\
set isActive to session is active\n\
set remaining to session time remaining\n\
set displayAllowed to display sleep allowed\n\
end tell\n\
return isActive as text & \"|\" & remaining as text & \"|\" & displayAllowed as text\n\
else\n\
return \"not-running\"\n\
end if";

/// End the current session. A no-op when nothing is running.
pub(crate) const STOP_SCRIPT: &str = "tell application \"Amphetamine\" to end session";

/// Build the AppleScript that starts a session.
///
/// Amphetamine's `start new session` takes a duration and an
/// interval unit. A timed session passes the minute count as
/// the duration with the `minutes` interval. An infinite
/// session is encoded as `duration:0, interval:0`;
/// `session time remaining` then reports `0`, which
/// [`parse_status_output`] maps back to [`SessionKind::Infinite`].
pub(crate) fn start_script(minutes: Option<u32>, display_sleep_allowed: bool) -> String {
    let (duration, interval) = match minutes {
        Some(m) => (m, "minutes"),
        None => (0, "0"),
    };
    format!(
        "tell application \"Amphetamine\" to start new session with options \
         {{duration:{duration}, interval:{interval}, displaySleepAllowed:{display_sleep_allowed}}}"
    )
}

// =========================================================
// Status parsing
// =========================================================

/// Interpret the [`STATUS_SCRIPT`] stdout into a
/// [`SessionStatus`].
///
/// The line is `not-running`, or three `|`-separated fields:
/// the active flag, the seconds remaining, and the
/// display-sleep flag. `session time remaining` overloads its
/// sign to encode the session kind: `0` is an infinite manual
/// session, a positive value is the countdown of a timed
/// session, and `-1`/`-2` mark a session Amphetamine manages
/// itself (Trigger / app / date based). When the active flag
/// is false the remaining value is not interpreted.
pub(crate) fn parse_status_output(stdout: &str) -> Result<SessionStatus, String> {
    let trimmed = stdout.trim();

    if trimmed == "not-running" {
        return Ok(SessionStatus::AppNotRunning);
    }

    let fields: Vec<&str> = trimmed.split('|').collect();
    if fields.len() != 3 {
        return Err(format!("unexpected Amphetamine status output: {trimmed:?}"));
    }

    let active = parse_bool(fields[0])
        .ok_or_else(|| format!("unexpected active flag in status output: {:?}", fields[0]))?;
    let remaining: i64 = fields[1].parse().map_err(|_| {
        format!(
            "unexpected remaining value in status output: {:?}",
            fields[1]
        )
    })?;
    let display_sleep_allowed = parse_bool(fields[2])
        .ok_or_else(|| format!("unexpected display flag in status output: {:?}", fields[2]))?;

    if !active {
        return Ok(SessionStatus::Inactive);
    }

    let kind = match remaining {
        0 => SessionKind::Infinite,
        secs if secs > 0 => {
            let remaining_secs = u32::try_from(secs)
                .map_err(|_| format!("remaining seconds out of range in status output: {secs}"))?;
            SessionKind::Timed { remaining_secs }
        }
        -1 | -2 => SessionKind::External,
        // `-3` conventionally means "no session"; combined with
        // an active flag it is contradictory, as is any other
        // negative sentinel we don't recognize.
        other => {
            return Err(format!(
                "contradictory Amphetamine status: active session with remaining {other}"
            ));
        }
    };

    Ok(SessionStatus::Active {
        kind,
        display_sleep_allowed,
    })
}

/// Parse the exact `true`/`false` AppleScript boolean text.
fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

// =========================================================
// Invocation
// =========================================================

/// The Amphetamine backend. Stateless: every method drives a
/// single `osascript` call and all session state lives in
/// Amphetamine itself.
pub(crate) struct AmphetamineBackend;

impl KeepAwakeBackend for AmphetamineBackend {
    fn status(&self) -> BackendFuture<'_, Result<SessionStatus, String>> {
        Box::pin(async {
            let result = run_osascript(STATUS_SCRIPT, STATUS_TIMEOUT).await?;
            parse_status_output(&String::from_utf8_lossy(&result.stdout))
        })
    }

    fn start(&self, req: SessionRequest) -> BackendFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let script = start_script(req.minutes, req.display_sleep_allowed);
            run_osascript(&script, ACTION_TIMEOUT).await.map(|_| ())
        })
    }

    fn stop(&self) -> BackendFuture<'_, Result<(), String>> {
        Box::pin(async { run_osascript(STOP_SCRIPT, ACTION_TIMEOUT).await.map(|_| ()) })
    }

    fn entry_icon(&self) -> Option<Icon> {
        Some(Icon::AppIcon(AMPHETAMINE_BUNDLE_ID.to_string()))
    }
}

/// Run one `osascript -e <script>` call and return the result
/// only on a clean exit. Failures are turned into
/// launcher-subtitle-friendly messages.
async fn run_osascript(script: &str, timeout: Duration) -> Result<CommandResult, String> {
    let result = command::run("osascript")
        .arg("-e")
        .arg(script)
        .timeout(timeout)
        .output()
        .await
        .map_err(describe_request_error)?;

    match result.exit_code {
        Some(0) => Ok(result),
        _ => Err(describe_exit_failure(&result)),
    }
}

/// Map the outcome of a failed command request to a user-facing
/// message. A refusal means the host did not start the command at all,
/// which is a manifest problem.
fn describe_request_error(error: RequestError<CommandError>) -> String {
    match error {
        RequestError::Rejected(StartError::PermissionDenied(reason)) => {
            format!("osascript is not permitted: {reason}")
        }
        RequestError::Rejected(other) => format!("could not start osascript: {other}"),
        RequestError::Failed(error) => describe_command_error(error),
        _ => "osascript gave no answer".to_string(),
    }
}

/// Map a host command error to a user-facing message.
fn describe_command_error(error: CommandError) -> String {
    match error {
        CommandError::SpawnFailed(detail) => format!("could not launch osascript: {detail}"),
        CommandError::Timeout => "Amphetamine did not respond in time".to_string(),
        CommandError::OutputTooLarge(..) => {
            "Amphetamine returned an unexpectedly large response".to_string()
        }
        CommandError::Other(detail) => format!("osascript failed: {detail}"),
        // A failure a later SDK names.
        _ => "osascript failed".to_string(),
    }
}

/// Build a message for a spawn that ran but exited non-zero or
/// was signaled. Prefers Amphetamine's own stderr when present.
fn describe_exit_failure(result: &CommandResult) -> String {
    let stderr = String::from_utf8_lossy(&result.stderr);
    let stderr = stderr.trim();
    if !stderr.is_empty() {
        return format!("Amphetamine command failed: {stderr}");
    }
    match (result.exit_code, &result.signal) {
        (Some(code), _) => format!("Amphetamine command failed (exit code {code})"),
        (None, Some(signal)) => format!("Amphetamine command was terminated by signal {signal}"),
        (None, None) => "Amphetamine command failed".to_string(),
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "amphetamine_tests.rs"]
mod tests;
