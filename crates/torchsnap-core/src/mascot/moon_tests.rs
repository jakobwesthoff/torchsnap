// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// The full moon of the total lunar eclipse on 2026-03-03 11:33 UTC
// and the new moon of the total solar eclipse on 2026-08-12 17:37 UTC.
const FULL_MOON: i64 = 1_772_537_580_000;
const NEW_MOON: i64 = 1_786_556_220_000;
const DAY: i64 = 86_400_000;

#[test]
fn reference_instants_are_the_dates_named() {
    use chrono::{TimeZone, Utc};
    assert_eq!(
        Utc.with_ymd_and_hms(2026, 3, 3, 11, 33, 0)
            .unwrap()
            .timestamp_millis(),
        FULL_MOON
    );
    assert_eq!(
        Utc.with_ymd_and_hms(2026, 8, 12, 17, 37, 0)
            .unwrap()
            .timestamp_millis(),
        NEW_MOON
    );
}

#[test]
fn phase_is_half_at_a_full_moon() {
    assert!((lunar_phase(FULL_MOON) - 0.5).abs() < 0.05);
}

#[test]
fn phase_is_next_to_zero_or_one_at_a_new_moon() {
    let phase = lunar_phase(NEW_MOON);
    assert!(phase.min(1.0 - phase) < 0.05);
}

#[test]
fn phase_stays_in_zero_to_one() {
    for day in 0..60 {
        let phase = lunar_phase(FULL_MOON + day * DAY);
        assert!((0.0..1.0).contains(&phase), "day {day}: {phase}");
    }
}

#[test]
fn distance_is_zero_on_the_day_of_a_full_moon() {
    assert_eq!(full_moon_distance(FULL_MOON), 0);
}

#[test]
fn distance_counts_whole_days_on_both_sides() {
    assert_eq!(full_moon_distance(FULL_MOON - DAY), 1);
    assert_eq!(full_moon_distance(FULL_MOON + DAY), 1);
}

#[test]
fn distance_leaves_the_one_day_window_three_days_away() {
    assert!(full_moon_distance(FULL_MOON - 3 * DAY) > 1);
    assert!(full_moon_distance(FULL_MOON + 3 * DAY) > 1);
}

#[test]
fn distance_is_about_half_a_lunar_month_at_a_new_moon() {
    assert!((14..=15).contains(&full_moon_distance(NEW_MOON)));
}
