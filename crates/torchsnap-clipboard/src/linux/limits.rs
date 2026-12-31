// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The limits of one read and why a read failed.

use crate::MAX_CHANGE_BYTES;
use crate::linux::x11::XServer;
use std::time::{Duration, Instant};

/// How long a read may wait for the next chunk. Each chunk restarts it,
/// as Chromium does, so a large image read slowly still arrives. Firefox
/// sends nothing until its PNG is encoded: 1.5 to 1.7 s for a 26 MB
/// image on Debian 13 KDE, about 4 s for 64 MiB, so the first chunk gets
/// 10 s. The X11 owner gives a requestor the same wait between two `INCR`
/// chunks.
pub(crate) const READ_IDLE_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest a read may take from data-control or a native X server.
/// On data-control it covers all formats of a change together, on X11 each
/// conversion. [`MAX_CHANGE_BYTES`] in this time needs 9 MiB/s.
const READ_TOTAL_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest a read may take from Xwayland, below Mutter's 15 s cap on a
/// transfer. A transfer Mutter cuts may look like a finished one.
const XWAYLAND_READ_TOTAL_TIMEOUT: Duration = Duration::from_secs(12);

/// The waits and the size one read may take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadLimits {
    pub(crate) idle: Duration,
    pub(crate) total: Duration,
    pub(crate) max_bytes: usize,
}

/// The limits of a content read over data-control or a native X server.
pub(crate) const CONTENT_READ_LIMITS: ReadLimits = ReadLimits {
    idle: READ_IDLE_TIMEOUT,
    total: READ_TOTAL_TIMEOUT,
    max_bytes: MAX_CHANGE_BYTES,
};

/// The limits of a content read over X11 from `server`.
pub(crate) const fn content_read_limits(server: XServer) -> ReadLimits {
    match server {
        XServer::Native => CONTENT_READ_LIMITS,
        XServer::Xwayland => ReadLimits {
            total: XWAYLAND_READ_TOTAL_TIMEOUT,
            ..CONTENT_READ_LIMITS
        },
    }
}

/// `TARGETS` is a list of type names, so it gets far less room than a
/// content, and a total that every server allows.
pub(crate) const TARGETS_READ_LIMITS: ReadLimits = ReadLimits {
    idle: READ_IDLE_TIMEOUT,
    total: XWAYLAND_READ_TOTAL_TIMEOUT,
    max_bytes: 1024 * 1024,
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
    #[error("it does not fit into the {limit} bytes it may take")]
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

    /// Starts the idle wait anew.
    pub(crate) fn restart_idle(&mut self, now: Instant) {
        self.last_chunk = now;
    }

    /// Counts a chunk of `bytes` and restarts the idle wait.
    pub(crate) fn on_chunk(&mut self, bytes: usize, now: Instant) -> Result<(), ReadFailure> {
        self.received = self.received.saturating_add(bytes);
        if self.received > self.limits.max_bytes {
            return Err(ReadFailure::TooLarge {
                limit: self.limits.max_bytes,
            });
        }
        self.restart_idle(now);
        Ok(())
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
