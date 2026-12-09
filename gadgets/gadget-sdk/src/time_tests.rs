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

// =========================================================
// The monotonic clock
// =========================================================

#[test]
fn the_monotonic_clock_never_reads_earlier_than_before() {
    let first = Instant::now();
    let second = Instant::now();

    assert!(second >= first);
    assert!(second.duration_since(first) < Duration::from_secs(5));
}

#[test]
fn elapsed_time_is_measured_from_the_instant() {
    let fakes = crate::testing::fakes();
    let started = Instant::now();

    fakes.advance_clock(Duration::from_millis(250));

    assert_eq!(started.elapsed(), Duration::from_millis(250));
}

#[test]
fn an_earlier_instant_gives_a_zero_duration_instead_of_a_panic() {
    let fakes = crate::testing::fakes();
    let earlier = Instant::now();
    fakes.advance_clock(Duration::from_millis(10));
    let later = Instant::now();

    assert_eq!(earlier.duration_since(later), Duration::ZERO);
}

#[test]
fn an_instant_plus_a_duration_lies_that_far_later() {
    let fakes = crate::testing::fakes();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(100);

    assert_eq!(deadline.duration_since(start), Duration::from_millis(100));
    fakes.advance_clock(Duration::from_millis(100));
    assert!(Instant::now() >= deadline);
}

#[test]
fn a_clock_step_advances_the_fake_clock_with_every_reading() {
    let fakes = crate::testing::fakes();
    fakes.clock_step(Duration::from_millis(30));

    let first = Instant::now();
    let second = Instant::now();
    let third = Instant::now();

    assert_eq!(second.duration_since(first), Duration::from_millis(30));
    assert_eq!(third.duration_since(second), Duration::from_millis(30));
}

#[test]
fn a_fresh_fake_clock_stands_still_between_readings() {
    let _fakes = crate::testing::fakes();

    assert_eq!(Instant::now(), Instant::now());
}

#[test]
fn the_local_time_is_the_hosts() {
    let fakes = crate::testing::fakes();
    fakes.set_local_now(1_796_774_400, -18_000);

    assert_eq!(
        local_now(),
        LocalTime {
            unix_seconds: 1_796_774_400,
            utc_offset_seconds: -18_000,
        }
    );
}
