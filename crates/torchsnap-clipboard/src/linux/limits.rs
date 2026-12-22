// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The limits of one read and why a read failed.

use std::time::{Duration, Instant};

/// How long a read may wait for the next chunk. Each chunk restarts it,
/// as Chromium does, so a large image read slowly still arrives.
pub(crate) const READ_IDLE_TIMEOUT: Duration = Duration::from_secs(5);
/// The longest one format's read may take, below Mutter's 15 s cap on a
/// transfer.
pub(crate) const READ_TOTAL_TIMEOUT: Duration = Duration::from_secs(12);
/// The largest format the history takes.
pub(crate) const MAX_FORMAT_BYTES: usize = 64 * 1024 * 1024;

/// The waits and the size one read may take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadLimits {
    pub(crate) idle: Duration,
    pub(crate) total: Duration,
    pub(crate) max_bytes: usize,
}

impl ReadLimits {
    /// These limits, with both waits ending at `deadline` at the latest.
    pub(crate) fn capped_at(&self, deadline: Instant, now: Instant) -> ReadLimits {
        let left = deadline.saturating_duration_since(now);
        ReadLimits {
            idle: self.idle.min(left),
            total: self.total.min(left),
            max_bytes: self.max_bytes,
        }
    }
}

pub(crate) const FORMAT_READ_LIMITS: ReadLimits = ReadLimits {
    idle: READ_IDLE_TIMEOUT,
    total: READ_TOTAL_TIMEOUT,
    max_bytes: MAX_FORMAT_BYTES,
};

/// The password hint is `secret`, six bytes, read before any content and
/// on the watch thread, so it gets a short wait.
pub(crate) const HINT_READ_LIMITS: ReadLimits = ReadLimits {
    idle: Duration::from_secs(1),
    total: Duration::from_secs(1),
    max_bytes: 64,
};

/// Why one format's read gave no bytes. Kept as data: the format is then
/// missing from the change, and the failure is logged.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadFailure {
    /// The owner refused this type, or its answer failed the format's
    /// check.
    #[error("the owner refused it or gave no valid answer")]
    Refused,
    #[error("the owner did not answer in time")]
    TimedOut,
    #[error("the answer is larger than {limit} bytes")]
    TooLarge { limit: usize },
    /// A newer change arrived (X11): the whole capture is dropped.
    #[error("a newer clipboard change replaced it")]
    Superseded,
    /// The watch is stopping (X11): the capture ends without delivery
    /// and the thread ends.
    #[error("the watch is stopping")]
    Stopped,
    /// The X connection broke (X11): the watch reconnects.
    #[error("the X connection broke")]
    XConnection(#[source] x11rb::errors::ConnectionError),
    /// The pipe broke (data-control).
    #[error("the pipe broke")]
    Pipe(#[source] std::io::Error),
}

/// The wait and size state of one read. Callers pass `now`, so the rules
/// are tested without a clock.
pub(crate) struct ReadBudget {
    limits: ReadLimits,
    started: Instant,
    last_chunk: Instant,
    received: usize,
}

impl ReadBudget {
    pub(crate) fn start(limits: &ReadLimits, now: Instant) -> Self {
        ReadBudget {
            limits: *limits,
            started: now,
            last_chunk: now,
            received: 0,
        }
    }

    /// How long the next wait may last, or `Err(TimedOut)` once either
    /// the idle wait or the total has run out.
    pub(crate) fn next_wait(&self, now: Instant) -> Result<Duration, ReadFailure> {
        let idle_end = self.last_chunk + self.limits.idle;
        let total_end = self.started + self.limits.total;
        idle_end
            .min(total_end)
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
            .ok_or(ReadFailure::TimedOut)
    }

    /// How many more bytes the read may take.
    pub(crate) fn remaining_bytes(&self) -> usize {
        self.limits.max_bytes.saturating_sub(self.received)
    }

    /// Counts a chunk of `bytes` and restarts the idle wait.
    pub(crate) fn on_chunk(&mut self, bytes: usize, now: Instant) -> Result<(), ReadFailure> {
        self.received = self.received.saturating_add(bytes);
        if self.received > self.limits.max_bytes {
            return Err(ReadFailure::TooLarge {
                limit: self.limits.max_bytes,
            });
        }
        self.last_chunk = now;
        Ok(())
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
