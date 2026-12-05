// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const DAY: i64 = 24 * 60 * 60;
const HOUR: i64 = 60 * 60;
const NOW_UNIX_SECONDS: i64 = 1_790_000_000;

#[test]
fn never_checked_is_due() {
    assert!(check_is_due(NOW_UNIX_SECONDS, None, None, CHECK_INTERVAL));
}

#[test]
fn due_once_the_interval_has_passed() {
    assert!(!check_is_due(
        NOW_UNIX_SECONDS,
        Some(NOW_UNIX_SECONDS - DAY + 1),
        None,
        CHECK_INTERVAL
    ));
    assert!(check_is_due(
        NOW_UNIX_SECONDS,
        Some(NOW_UNIX_SECONDS - DAY),
        None,
        CHECK_INTERVAL
    ));
}

#[test]
fn last_check_in_the_future_is_due() {
    assert!(check_is_due(
        NOW_UNIX_SECONDS,
        Some(NOW_UNIX_SECONDS + HOUR),
        None,
        CHECK_INTERVAL
    ));
}

#[test]
fn a_failure_holds_the_next_attempt_back_for_an_hour() {
    let failed_at_unix_seconds = NOW_UNIX_SECONDS;
    // Failed at 09:00: not again at 09:15, again at 10:00.
    assert!(!check_is_due(
        failed_at_unix_seconds + 15 * 60,
        None,
        Some(failed_at_unix_seconds),
        CHECK_INTERVAL
    ));
    assert!(check_is_due(
        failed_at_unix_seconds + HOUR,
        None,
        Some(failed_at_unix_seconds),
        CHECK_INTERVAL
    ));
}

#[test]
fn a_failure_does_not_make_a_recent_check_due() {
    let checked_at_unix_seconds = NOW_UNIX_SECONDS - HOUR * 2;
    assert!(!check_is_due(
        NOW_UNIX_SECONDS,
        Some(checked_at_unix_seconds),
        Some(NOW_UNIX_SECONDS - HOUR * 3),
        CHECK_INTERVAL
    ));
}

#[test]
fn a_failure_in_the_future_does_not_block() {
    assert!(check_is_due(
        NOW_UNIX_SECONDS,
        None,
        Some(NOW_UNIX_SECONDS + HOUR),
        CHECK_INTERVAL
    ));
}

#[test]
fn interval_defaults_and_overrides() {
    assert_eq!(interval_from_env(None), CHECK_INTERVAL);
    assert_eq!(interval_from_env(Some("90")), Duration::from_secs(90));
}

#[test]
fn bad_interval_falls_back_to_the_default() {
    assert_eq!(interval_from_env(Some("soon")), CHECK_INTERVAL);
}

#[test]
fn interval_override() {
    assert_eq!(parse_interval_override(None).unwrap(), None);
    assert_eq!(parse_interval_override(Some(" ")).unwrap(), None);
    assert_eq!(
        parse_interval_override(Some("120")).unwrap(),
        Some(Duration::from_secs(120))
    );
    assert!(parse_interval_override(Some("0")).is_err());
    assert!(parse_interval_override(Some("a day")).is_err());
}
