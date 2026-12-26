// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

/// The milliseconds `SystemTime` itself reports, read without the helper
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
fn a_fraction_of_a_millisecond_is_cut_not_rounded() {
    assert_eq!(unix_ms(UNIX_EPOCH + Duration::from_micros(2_999)), 2);
}

#[test]
fn a_time_before_the_epoch_reads_as_zero() {
    assert_eq!(unix_ms(UNIX_EPOCH - Duration::from_secs(1)), 0);
}

#[test]
fn a_time_too_far_ahead_for_an_i64_saturates() {
    let beyond = Duration::from_millis(u64::MAX);
    // Some platforms cannot hold a `SystemTime` this far out; then there
    // is nothing to saturate.
    if let Some(time) = UNIX_EPOCH.checked_add(beyond) {
        assert_eq!(unix_ms(time), i64::MAX);
    }
}

#[test]
fn the_local_time_lies_between_two_readings_of_the_system_clock() {
    let before = system_unix_ms() / 1000;
    let read = local_now();
    let after = system_unix_ms() / 1000;

    assert!(
        (before..=after).contains(&read.unix_seconds),
        "{} outside {before}..={after}",
        read.unix_seconds
    );
}

#[test]
fn the_local_offset_is_the_time_zones_offset_at_that_instant() {
    let read = local_now();
    let instant = Timestamp::from_second(read.unix_seconds).expect("the present is a timestamp");

    assert_eq!(
        read.utc_offset_seconds,
        TimeZone::system().to_offset(instant).seconds()
    );
}

#[test]
fn a_time_beyond_the_years_jiff_holds_is_the_nearest_it_does() {
    let far = Duration::from_secs(400_000_000_000);

    assert_eq!(
        time_in(UNIX_EPOCH + far, TimeZone::UTC).timestamp(),
        Timestamp::MAX
    );
    assert_eq!(
        time_in(UNIX_EPOCH - far, TimeZone::UTC).timestamp(),
        Timestamp::MIN
    );
}

/// Set in the child process of
/// [`a_changed_time_zone_counts_at_the_next_reading`].
const ZONE_CHANGE_CHILD: &str = "TORCHSNAP_ZONE_CHANGE_CHILD";

/// The test runs itself again as the only test of a process, where it may
/// change the environment.
#[test]
fn a_changed_time_zone_counts_at_the_next_reading() {
    if std::env::var_os(ZONE_CHANGE_CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "time::tests::a_changed_time_zone_counts_at_the_next_reading",
                "--test-threads=1",
            ])
            .env(ZONE_CHANGE_CHILD, "1")
            .output()
            .expect("the child runs");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}
{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    for (zone, offset) in [
        ("Asia/Tokyo", 9 * 3600),
        ("America/Phoenix", -7 * 3600),
        ("UTC", 0),
        ("Asia/Kathmandu", 5 * 3600 + 45 * 60),
        ("no zone at all", 0),
        ("", 0),
    ] {
        // SAFETY: this process runs one test, and nothing else in it reads
        // the environment meanwhile.
        unsafe { std::env::set_var("TZ", zone) };
        assert_eq!(local_now().utc_offset_seconds, offset, "{zone:?}");
    }
}
