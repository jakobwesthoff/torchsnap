// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The clock of one call
//
// A call's limit and its slow time are both counted in wall time
// from its start. Some work of the host is not to count against
// either, such as a VACUUM, which takes as long as the database is
// large. That work holds the clock. The epoch callback, the waits
// in the host and the watch for slow calls all read this one clock,
// so they agree on how long the call has run.
// =========================================================

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// When a call started and what of the time since does not count. Every
/// method takes the time as an argument, so tests drive it with made-up
/// instants.
pub(crate) struct CallClock {
    started: Instant,
    state: Mutex<Uncounted>,
}

#[derive(Default)]
struct Uncounted {
    /// Since when the clock is held.
    held_since: Option<Instant>,
    /// The time of the holds that ended.
    total: Duration,
}

impl CallClock {
    pub(crate) fn started(at: Instant) -> Arc<Self> {
        Arc::new(Self {
            started: at,
            state: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Uncounted> {
        // Plain values, which a panic elsewhere leaves readable.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The time of the call that counts, up to `now`.
    pub(crate) fn elapsed(&self, now: Instant) -> Duration {
        let state = self.lock();
        let until = state.held_since.unwrap_or(now);
        until
            .saturating_duration_since(self.started)
            .saturating_sub(state.total)
    }

    /// The instant a call with `limit` is out of time. The holds that
    /// ended moved it; one that lasts does not, as no wait in the host
    /// runs beside it.
    pub(crate) fn deadline(&self, limit: Duration) -> Instant {
        self.started + limit + self.lock().total
    }

    /// Stops the clock at `now`, until the returned value drops. A call
    /// does one thing at a time, so holds do not nest.
    pub(crate) fn hold(self: &Arc<Self>, now: Instant) -> Held {
        self.lock().held_since = Some(now);
        Held {
            clock: Arc::clone(self),
        }
    }

    fn release(&self, now: Instant) {
        let mut state = self.lock();
        if let Some(since) = state.held_since.take() {
            state.total += now.saturating_duration_since(since);
        }
    }
}

/// Holds a [`CallClock`], which goes on when this drops, in an unwind as
/// well.
#[must_use = "the clock goes on when this drops"]
pub(crate) struct Held {
    clock: Arc<CallClock>,
}

impl Held {
    /// Ends the hold at `now`. A test ends it with a made-up instant;
    /// otherwise the drop ends it.
    #[cfg(test)]
    pub(crate) fn end_at(self, now: Instant) {
        self.clock.release(now);
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.clock.release(Instant::now());
    }
}

#[cfg(test)]
#[path = "call_clock_tests.rs"]
mod tests;
