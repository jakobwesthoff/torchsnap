// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// The milliseconds `SystemTime` itself reports, read without the helpers
/// under test.
fn system_unix_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the test machine's clock is after 1970")
            .as_millis(),
    )
    .expect("the clock fits an i64 of milliseconds")
}

#[test]
fn the_clock_in_milliseconds_lies_between_two_readings_of_the_system_clock() {
    let before = system_unix_ms();
    let read = now_unix_ms();
    let after = system_unix_ms();

    assert!(
        (before..=after).contains(&read),
        "{read} outside {before}..={after}"
    );
}

#[test]
fn the_clock_in_seconds_lies_between_two_readings_of_the_system_clock() {
    let before = system_unix_ms() / 1000;
    let read = now_unix_seconds();
    let after = system_unix_ms() / 1000;

    assert!(
        (before..=after).contains(&read),
        "{read} outside {before}..={after}"
    );
}

#[test]
fn a_time_after_the_epoch_reads_as_its_milliseconds() {
    assert_eq!(unix_ms(UNIX_EPOCH), 0);
    assert_eq!(unix_ms(UNIX_EPOCH + Duration::from_millis(1_500)), 1_500);
}

#[test]
fn a_time_before_the_epoch_reads_as_zero() {
    assert_eq!(unix_ms(UNIX_EPOCH - Duration::from_secs(1)), 0);
}
