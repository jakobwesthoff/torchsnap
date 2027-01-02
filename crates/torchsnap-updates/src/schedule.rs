// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When the next automatic update check is due.
//!
//! The scheduler wakes up on a short tick and asks [`check_is_due`]
//! instead of sleeping for the whole interval. A sleep of 24 hours
//! would drift with the Mac's sleep and clock changes; comparing wall
//! clock timestamps on every tick does not.
//!
//! All times are Unix seconds, as stored in the settings.

use std::time::Duration;

/// Time between two successful automatic checks.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Minimum time between a failed check and the next attempt, so an
/// offline Mac retries within the hour instead of waiting a whole day,
/// without asking the feed on every tick.
pub const FAILURE_RETRY_DELAY: Duration = Duration::from_secs(60 * 60);

/// Whether an automatic check should run now.
///
/// `last_check` is the last successful check, persisted across
/// restarts. `last_failure` is the last failed attempt since this
/// process started; failures do not advance `last_check`.
///
/// A `last_check` in the future (the clock was set back) counts as
/// due, otherwise the check would stay silent until the clock caught
/// up again.
pub fn check_is_due(
    now_unix_seconds: i64,
    last_check_unix_seconds: Option<i64>,
    last_failure_unix_seconds: Option<i64>,
    interval: Duration,
) -> bool {
    if let Some(failed_at_unix_seconds) = last_failure_unix_seconds
        && failed_at_unix_seconds <= now_unix_seconds
        && now_unix_seconds - failed_at_unix_seconds < FAILURE_RETRY_DELAY.as_secs() as i64
    {
        return false;
    }
    match last_check_unix_seconds {
        None => true,
        Some(checked_at_unix_seconds) if checked_at_unix_seconds > now_unix_seconds => true,
        Some(checked_at_unix_seconds) => {
            now_unix_seconds - checked_at_unix_seconds >= interval.as_secs() as i64
        }
    }
}

/// Delay of the first automatic check after startup, so the check does
/// not compete with loading gadgets and the launcher.
pub const STARTUP_DELAY: Duration = Duration::from_secs(10);

/// How often the scheduler asks [`check_is_due`].
pub const SCHEDULER_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// Environment variable that shortens or lengthens [`CHECK_INTERVAL`]
/// for testing, in seconds.
pub const INTERVAL_OVERRIDE_VAR: &str = "TORCHSNAP_UPDATE_INTERVAL";

/// Parse the interval override. Unset or blank means the default; a
/// value that is not a positive number of seconds is an error.
pub fn parse_interval_override(value: Option<&str>) -> anyhow::Result<Option<Duration>> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => match raw.parse::<u64>() {
            Ok(seconds) if seconds > 0 => Ok(Some(Duration::from_secs(seconds))),
            _ => anyhow::bail!(
                "{INTERVAL_OVERRIDE_VAR} must be a positive number of seconds, not '{raw}'"
            ),
        },
    }
}

/// The check interval, honoring [`INTERVAL_OVERRIDE_VAR`]. A bad value
/// is reported and the default used.
pub fn interval_from_env(value: Option<&str>) -> Duration {
    match parse_interval_override(value) {
        Ok(Some(interval)) => {
            log::warn!(
                variable = INTERVAL_OVERRIDE_VAR, seconds = interval.as_secs();
                "Set the update interval from {INTERVAL_OVERRIDE_VAR}: {} s",
                interval.as_secs()
            );
            interval
        }
        Ok(None) => CHECK_INTERVAL,
        Err(e) => {
            log::warn!(
                reason:% = format_args!("{e:#}");
                "Used the default update interval: {e:#}"
            );
            CHECK_INTERVAL
        }
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
