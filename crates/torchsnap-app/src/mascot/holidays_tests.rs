// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use chrono::TimeZone;

/// A wall-clock time; the checks read local fields, so the offset
/// does not matter and any one will do.
fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
    FixedOffset::east_opt(3600)
        .expect("the offset is within a day")
        .with_ymd_and_hms(year, month, day, hour, minute, 0)
        .unwrap()
}

#[test]
fn easter_sunday_falls_on_the_known_dates() {
    for (year, month, day) in [
        (2008, 3, 23),
        (2019, 4, 21),
        (2024, 3, 31),
        (2026, 4, 5),
        (2038, 4, 25),
        (2285, 3, 22),
    ] {
        assert_eq!(
            easter_date(year),
            NaiveDate::from_ymd_opt(year, month, day),
            "{year}"
        );
    }
}

#[test]
fn halloween_window() {
    assert!(!is_halloween(&at(2026, 10, 23, 23, 59)));
    assert!(is_halloween(&at(2026, 10, 24, 0, 0)));
    assert!(is_halloween(&at(2026, 10, 31, 23, 59)));
    assert!(!is_halloween(&at(2026, 11, 1, 0, 0)));
}

#[test]
fn christmas_window() {
    assert!(!is_christmas(&at(2026, 12, 19, 23, 59)));
    assert!(is_christmas(&at(2026, 12, 20, 0, 0)));
    assert!(is_christmas(&at(2026, 12, 26, 23, 59)));
    assert!(!is_christmas(&at(2026, 12, 27, 0, 0)));
}

#[test]
fn new_year_window() {
    assert!(!is_new_year(&at(2026, 12, 31, 19, 59)));
    assert!(is_new_year(&at(2026, 12, 31, 20, 0)));
    assert!(is_new_year(&at(2027, 1, 1, 11, 59)));
    assert!(!is_new_year(&at(2027, 1, 1, 12, 0)));
}

#[test]
fn easter_window_runs_from_good_friday_to_easter_monday() {
    // Easter Sunday 2026 is April 5.
    assert!(!is_easter(&at(2026, 4, 2, 23, 59)));
    assert!(is_easter(&at(2026, 4, 3, 0, 0)));
    assert!(is_easter(&at(2026, 4, 6, 23, 59)));
    assert!(!is_easter(&at(2026, 4, 7, 0, 0)));
}

#[test]
fn easter_window_holds_in_march() {
    // Easter 2027 is March 28.
    assert!(is_easter(&at(2027, 3, 26, 0, 0)));
    assert!(is_easter(&at(2027, 3, 29, 23, 59)));
    assert!(!is_easter(&at(2027, 3, 25, 23, 59)));
    assert!(!is_easter(&at(2027, 3, 30, 0, 0)));
}

#[test]
fn active_holidays_lists_each_active_holiday() {
    assert_eq!(
        active_holidays(&at(2026, 10, 30, 0, 0)),
        [Holiday::Halloween]
    );
    assert_eq!(
        active_holidays(&at(2026, 12, 24, 0, 0)),
        [Holiday::Christmas]
    );
    assert_eq!(
        active_holidays(&at(2026, 12, 31, 22, 0)),
        [Holiday::NewYear]
    );
    assert_eq!(active_holidays(&at(2026, 4, 5, 0, 0)), [Holiday::Easter]);
}

#[test]
fn active_holidays_is_empty_outside_every_holiday() {
    assert!(active_holidays(&at(2026, 7, 15, 0, 0)).is_empty());
}
