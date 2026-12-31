// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How often a crashed gadget is started again (ADR 115).

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use torchsnap_gadget_runtime::runtime::clock::Clock;

/// How many crashes within [`CRASH_WINDOW`] end in a restart. The next one
/// turns the gadget off.
const RESTARTS_PER_WINDOW: usize = 3;

const CRASH_WINDOW: Duration = Duration::from_secs(60 * 60);

/// What follows a crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterCrash {
    Restart,
    TurnOff,
}

/// The crashes of one gadget in the last hour.
pub(crate) struct CrashLimit {
    clock: Arc<dyn Clock>,
    recent: Mutex<Vec<Instant>>,
}

impl CrashLimit {
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            recent: Mutex::default(),
        }
    }

    /// Record a crash and say what follows it.
    pub(crate) fn record_crash(&self) -> AfterCrash {
        let now = self.clock.now();
        let mut recent = self.lock();
        recent.retain(|crash| now.saturating_duration_since(*crash) < CRASH_WINDOW);
        recent.push(now);
        if recent.len() <= RESTARTS_PER_WINDOW {
            AfterCrash::Restart
        } else {
            AfterCrash::TurnOff
        }
    }

    /// Start the count at zero.
    pub(crate) fn reset(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Instant>> {
        self.recent.lock().expect("no panic while the lock is held")
    }
}
