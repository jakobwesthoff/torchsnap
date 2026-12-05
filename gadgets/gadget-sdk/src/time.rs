// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Timers a task can wait on.

use std::convert::Infallible;
use std::time::Duration;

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
