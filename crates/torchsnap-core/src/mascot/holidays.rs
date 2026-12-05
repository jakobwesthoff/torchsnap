// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Holiday windows, read from the local wall clock of the instant.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Timelike};

/// Easter Sunday of `year` by the Anonymous Gregorian algorithm
/// (Meeus/Jones/Butcher). Returns `None` for a year chrono cannot hold.
pub fn easter_date(year: i32) -> Option<NaiveDate> {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32)
}

/// October 24 to 31.
pub fn is_halloween(now: &DateTime<FixedOffset>) -> bool {
    now.month0() == 9 && now.day() >= 24
}

/// December 20 to 26.
pub fn is_christmas(now: &DateTime<FixedOffset>) -> bool {
    now.month0() == 11 && (20..=26).contains(&now.day())
}

/// December 31 from 20:00 until January 1 before 12:00.
pub fn is_new_year(now: &DateTime<FixedOffset>) -> bool {
    let (month, day, hour) = (now.month0(), now.day(), now.hour());
    (month == 11 && day == 31 && hour >= 20) || (month == 0 && day == 1 && hour < 12)
}

/// Good Friday (two days before Easter Sunday) through Easter Monday.
pub fn is_easter(now: &DateTime<FixedOffset>) -> bool {
    let today = now.date_naive();
    let year = now.year();

    // The neighbouring years are checked as well, so the window needs no
    // special case around the turn of the year.
    [year - 1, year, year + 1]
        .into_iter()
        .filter_map(easter_date)
        .any(|easter| {
            let diff = today.signed_duration_since(easter).num_days();
            (-2..=1).contains(&diff)
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holiday {
    Halloween,
    Christmas,
    NewYear,
    Easter,
}

/// Every holiday active at `now`, in the order Halloween, Christmas,
/// New Year, Easter.
pub fn active_holidays(now: &DateTime<FixedOffset>) -> Vec<Holiday> {
    let mut active = Vec::new();
    if is_halloween(now) {
        active.push(Holiday::Halloween);
    }
    if is_christmas(now) {
        active.push(Holiday::Christmas);
    }
    if is_new_year(now) {
        active.push(Holiday::NewYear);
    }
    if is_easter(now) {
        active.push(Holiday::Easter);
    }
    active
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// A wall-clock time; the checks read local fields, so the offset
    /// does not matter and any one will do.
    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .unwrap()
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
}
