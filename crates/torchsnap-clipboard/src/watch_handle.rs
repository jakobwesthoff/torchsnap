// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The handle that keeps a watch running.

use crate::delivery::Delivery;
use std::sync::Arc;

/// Stops its watch when dropped. Once `drop` returns, the callback is
/// never called again; drop blocks until a callback that runs at that
/// moment returns. Never drop it while holding a lock the callback takes,
/// nor inside the callback: both deadlock.
///
/// Drop does not join the watch thread, which may sit in a read for up
/// to 12 s; that thread ends on its own and its results go nowhere.
pub struct WatchHandle {
    delivery: Arc<Delivery>,
    /// Stops the backend: the watcher's `CancelHandle` (data-control), a
    /// byte on the wake socket (X11), the flag and condvar of the poll
    /// loop (macOS).
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl WatchHandle {
    pub(crate) fn new(delivery: Arc<Delivery>, stop: Box<dyn FnOnce() + Send>) -> Self {
        WatchHandle {
            delivery,
            stop: Some(stop),
        }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
        self.delivery.stop();
    }
}

impl std::fmt::Debug for WatchHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchHandle")
            .finish_non_exhaustive()
    }
}
