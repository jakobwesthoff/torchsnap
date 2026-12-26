// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A point in time written as text. A relative time ("5 min ago") changes
//! with the clock, so whatever shows one redraws it every
//! [`REDRAW_INTERVAL`]; a date or date-time never changes on its own.
//!
//! The clock is a [`TimeSource`], so tests move it by hand.

use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use torchsnap_ui_kit::tokens::TimeStyle;

/// The present, with the offset from UTC that decides which calendar day
/// it is. One offset serves both ends of a comparison, so a time across a
/// change of daylight saving is off by that hour at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub unix_seconds: i64,
    pub utc_offset_seconds: i32,
}

/// Where the time comes from.
pub trait TimeSource: Send + Sync {
    fn now(&self) -> Now;
}

/// The system clock and the local time zone.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl TimeSource for SystemClock {
    fn now(&self) -> Now {
        // jiff remembers the system's zone for five minutes. Without that
        // memory a change of the zone shows at the next redraw.
        jiff::tz::reset_system_time_zone_cache();
        let zone = TimeZone::try_system().unwrap_or(TimeZone::UTC);
        let now = Timestamp::now();
        Now {
            unix_seconds: now.as_second(),
            utc_offset_seconds: zone.to_offset(now).seconds(),
        }
    }
}

const SECONDS_PER_DAY: i64 = 86_400;
/// 0001-01-01 and 9999-12-31 in local seconds: the dates the text can
/// name with four digits.
const FIRST_LOCAL_SECOND: i64 = -62_135_596_800;
const LAST_LOCAL_SECOND: i64 = 253_402_300_799;

/// Local seconds of `unix_seconds`, when the date has four digits.
fn local(unix_seconds: i64, offset: i32) -> Option<i64> {
    let local = unix_seconds.checked_add(i64::from(offset))?;
    (FIRST_LOCAL_SECOND..=LAST_LOCAL_SECOND)
        .contains(&local)
        .then_some(local)
}

/// Year, month and day of a day count from 1970-01-01 (the civil date of
/// the proleptic Gregorian calendar).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn date_text(local_seconds: i64, with_time: bool) -> String {
    let (year, month, day) = civil_from_days(local_seconds.div_euclid(SECONDS_PER_DAY));
    if !with_time {
        return format!("{year:04}-{month:02}-{day:02}");
    }
    let seconds_of_day = local_seconds.rem_euclid(SECONDS_PER_DAY);
    let (hour, minute) = (seconds_of_day / 3_600, seconds_of_day % 3_600 / 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// `unix_seconds` written in `style` as of `now`. A time in the future
/// reads "just now"; a time that has no four-digit date reads "unknown
/// date". Nothing here can overflow.
pub fn format_time(style: TimeStyle, unix_seconds: i64, now: Now) -> String {
    let Some(then) = local(unix_seconds, now.utc_offset_seconds) else {
        return "unknown date".to_owned();
    };
    match style {
        TimeStyle::Date => date_text(then, false),
        TimeStyle::DateTime => date_text(then, true),
        TimeStyle::Relative => {
            let age = now
                .unix_seconds
                .checked_sub(unix_seconds)
                .unwrap_or(i64::MAX);
            if age < 60 {
                return "just now".to_owned();
            }
            if age < 3_600 {
                return format!("{} min ago", age / 60);
            }
            let Some(today) = local(now.unix_seconds, now.utc_offset_seconds) else {
                return date_text(then, false);
            };
            let days_ago = today.div_euclid(SECONDS_PER_DAY) - then.div_euclid(SECONDS_PER_DAY);
            match days_ago {
                0 if age < SECONDS_PER_DAY => format!("{} h ago", age / 3_600),
                1 => "yesterday".to_owned(),
                _ => date_text(then, false),
            }
        }
    }
}

/// How often a relative time redraws: the finest step it writes is a
/// minute.
pub(crate) const REDRAW_INTERVAL: Duration = Duration::from_secs(60);

#[cfg(test)]
#[path = "time_format_tests.rs"]
mod tests;
