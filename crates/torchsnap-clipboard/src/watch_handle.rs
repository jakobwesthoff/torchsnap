// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The handle that keeps a watch running.

/// Stops its watch when dropped. Once `drop` returns, the callback is
/// never called again; drop blocks until a callback that runs at that
/// moment returns. Never drop it while holding a lock the callback takes,
/// nor inside the callback: both deadlock.
///
/// Drop does not join the watch thread, which ends on its own. A
/// data-control read that has begun runs on for up to 60 s and its result
/// goes nowhere. X11 ends its read at the stop.
#[must_use = "dropping the handle ends the watch"]
pub struct WatchHandle {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl WatchHandle {
    /// A handle whose drop calls `stop`. A fake clipboard makes its own
    /// with it.
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        WatchHandle {
            stop: Some(Box::new(stop)),
        }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

impl std::fmt::Debug for WatchHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchHandle")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "watch_handle_tests.rs"]
mod tests;
