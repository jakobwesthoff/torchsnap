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

/// The system clock and the local time zone, read through chrono's
/// `Local` like the launcher's `time` primitive, so a gadget's date and
/// the launcher's agree.
pub fn local_now() -> LocalNow {
    use chrono::Offset;
    let now = chrono::Local::now();
    LocalNow {
        unix_seconds: now.timestamp(),
        utc_offset_seconds: now.offset().fix().local_minus_utc(),
    }
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod tests;
