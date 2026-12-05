// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Timers a task can wait on and the clock.
//!
//! Points in time are counts since the Unix epoch in an `i64`. A clock
//! set before 1970 reads as 0.

use std::convert::Infallible;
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
