// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Timers a task can wait on and the clock.
//!
//! Points in time are counts since the Unix epoch in an `i64`. A clock
//! set before 1970 reads as 0.

use std::convert::Infallible;
use std::ops::Add;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::executor::{RequestError, Slept, awaited, settled};
use crate::imports::requests;

/// Wait for `duration`. The host runs the timer, so the wait costs the
/// gadget nothing while it lasts. The host rounds the time up to at least
/// 50 ms and to at most `u32::MAX` milliseconds.
pub async fn sleep(duration: Duration) -> Result<(), RequestError<Infallible>> {
    let milliseconds = u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
    let started = requests::start_sleep(milliseconds);
    settled(awaited::<Slept>(started).await.map(|Slept| Ok(())))
}

/// The current time in milliseconds since the Unix epoch.
pub fn now_unix_ms() -> i64 {
    unix_ms(SystemTime::now())
}

/// The current time in seconds since the Unix epoch.
pub fn now_unix_seconds() -> i64 {
    now_unix_ms() / 1000
}

// =========================================================
// The local time
// =========================================================

/// The host's time and the offset of its time zone from UTC at that
/// instant. The local date and time of day are those of
/// `unix_seconds + utc_offset_seconds` read as UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub unix_seconds: i64,
    pub utc_offset_seconds: i32,
}

/// The host's time with its UTC offset. The component's own clock
/// ([`now_unix_ms`]) has no time zone, so the local date comes from
/// here.
pub fn local_now() -> LocalTime {
    let now = crate::imports::platform::local_now();
    LocalTime {
        unix_seconds: now.unix_seconds,
        utc_offset_seconds: now.utc_offset_seconds,
    }
}

// =========================================================
// The monotonic clock
// =========================================================

/// A point on a clock that only moves forward, for measuring how long
/// work took. The wall clock of [`now_unix_ms`] can be set back, so a
/// deadline measured on it can fail to arrive. Under the `testing` feature
/// the clock is the fake one: it stands still until the test moves it
/// (`Fakes::advance_clock`, `Fakes::clock_step`, `elapse`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(Duration);

impl Instant {
    /// The clock's reading now.
    pub fn now() -> Self {
        Self(monotonic_reading())
    }

    /// The time from `earlier` to this instant, zero when `earlier` is
    /// the later one.
    pub fn duration_since(&self, earlier: Instant) -> Duration {
        self.0.saturating_sub(earlier.0)
    }

    /// The time from this instant to now.
    pub fn elapsed(&self) -> Duration {
        Instant::now().duration_since(*self)
    }
}

impl Add<Duration> for Instant {
    type Output = Instant;

    fn add(self, duration: Duration) -> Instant {
        Instant(self.0.saturating_add(duration))
    }
}

/// The time since the clock's first reading. A component has one thread,
/// so a plain `static` origin does not need a lock.
#[cfg(not(feature = "testing"))]
fn monotonic_reading() -> Duration {
    use std::sync::OnceLock;
    static ORIGIN: OnceLock<std::time::Instant> = OnceLock::new();
    ORIGIN.get_or_init(std::time::Instant::now).elapsed()
}

#[cfg(feature = "testing")]
fn monotonic_reading() -> Duration {
    crate::testing::host::monotonic_reading()
}

/// `time` in whole milliseconds since the Unix epoch: 0 before the epoch
/// and `i64::MAX` beyond what an `i64` holds.
fn unix_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
        i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
    })
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod tests;
