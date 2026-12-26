// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Points in time as counts since the Unix epoch, in the signed integers
//! the host stores them in.
//!
//! A clock set before 1970 reads as 0. Every event then looks as old as
//! the epoch rather than failing, and the callers recover once the clock
//! is right.

use std::time::{SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

/// `time` in milliseconds since the Unix epoch, cut down to a whole
/// millisecond. A time before the epoch is 0 and one beyond `i64::MAX`
/// milliseconds is `i64::MAX`.
pub fn unix_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
        i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
    })
}

/// The current time in milliseconds since the Unix epoch.
pub fn now_unix_ms() -> i64 {
    unix_ms(SystemTime::now())
}

/// The current time in seconds since the Unix epoch.
pub fn now_unix_seconds() -> i64 {
    now_unix_ms() / 1000
}

/// The present and the offset of the local time zone from UTC at that
/// instant, which decides the calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalNow {
    pub unix_seconds: i64,
    pub utc_offset_seconds: i32,
}

/// The system clock and the local time zone. The launcher's `time`
/// primitive reads both the same way, so a gadget's date and the
/// launcher's agree.
pub fn local_now() -> LocalNow {
    let now = local_time(SystemTime::now());
    LocalNow {
        unix_seconds: now.timestamp().as_second(),
        utc_offset_seconds: now.offset().seconds(),
    }
}

/// The time zone the system is set to, UTC when it names none.
///
/// jiff remembers the answer for five minutes, in which a user who changed
/// the zone would still see times of the old one. Dropping that memory costs
/// a look at `TZ` and `/etc/localtime`; the rules of the zone stay cached.
pub fn local_zone() -> TimeZone {
    jiff::tz::reset_system_time_zone_cache();
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

/// `time` on the wall clock of [`local_zone`].
pub fn local_time(time: SystemTime) -> ZonedDateTime {
    time_in(time, local_zone())
}

/// `time` on the wall clock of `zone`. The panic hook reads the clock, so
/// this never panics: a time outside the years -9999 to 9999 becomes the
/// first or the last one jiff holds.
pub fn time_in(time: SystemTime, zone: TimeZone) -> ZonedDateTime {
    let nearest = if time < UNIX_EPOCH {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    };
    Timestamp::try_from(time)
        .unwrap_or(nearest)
        .to_zoned_datetime(zone)
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod tests;
