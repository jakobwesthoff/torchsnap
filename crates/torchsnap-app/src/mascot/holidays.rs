// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Holiday windows, read from the local wall clock of the instant.

use jiff::ZonedDateTime;
use jiff::civil::Date;

/// Easter Sunday of `year` by the Anonymous Gregorian algorithm
/// (Meeus/Jones/Butcher). Returns `None` for a year jiff cannot hold.
pub fn easter_date(year: i16) -> Option<Date> {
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
    Date::new(year, month as i8, day as i8).ok()
}

/// October 24 to 31.
pub fn is_halloween(now: &ZonedDateTime) -> bool {
    now.month() == 10 && now.day() >= 24
}

/// December 20 to 26.
pub fn is_christmas(now: &ZonedDateTime) -> bool {
    now.month() == 12 && (20..=26).contains(&now.day())
}

/// December 31 from 20:00 until January 1 before 12:00.
pub fn is_new_year(now: &ZonedDateTime) -> bool {
    let (month, day, hour) = (now.month(), now.day(), now.hour());
    (month == 12 && day == 31 && hour >= 20) || (month == 1 && day == 1 && hour < 12)
}

/// Good Friday (two days before Easter Sunday) through Easter Monday.
pub fn is_easter(now: &ZonedDateTime) -> bool {
    let today = now.date();
    let year = now.year();

    // The neighbouring years are checked as well, so the window needs no
    // special case around the turn of the year.
    [year - 1, year, year + 1]
        .into_iter()
        .filter_map(easter_date)
        .any(|easter| {
            let days_after = (today - easter).get_days();
            (-2..=1).contains(&days_after)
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
pub fn active_holidays(now: &ZonedDateTime) -> Vec<Holiday> {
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
#[path = "holidays_tests.rs"]
mod tests;
