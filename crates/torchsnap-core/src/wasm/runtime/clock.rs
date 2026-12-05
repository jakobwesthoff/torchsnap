// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clock
//
// The request table and the lane judge ages (a stamp's ten
// seconds, the wait before a self-wake, how long a call has run).
// They read the time through this trait so a test moves it by
// hand instead of sleeping.
// =========================================================

use std::time::Instant;

pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

/// The wall clock of the process.
pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
