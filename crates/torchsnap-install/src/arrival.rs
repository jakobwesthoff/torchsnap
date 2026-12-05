// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When the install queue starts to matter to the user.
//!
//! A window that shows the review comes forward when requests appear:
//! when it opens with some already waiting, and whenever the queue goes
//! from empty to non-empty. It stays quiet while the queue remains
//! non-empty, so a user who navigated away from the review is not pulled
//! back by every later change.

use tokio::sync::watch;

use super::queue::InstallRequestView;

/// Tracks whether the queue was empty at the last snapshot it saw.
#[derive(Debug)]
pub struct QueueArrival {
    was_empty: bool,
}

impl Default for QueueArrival {
    fn default() -> Self {
        Self::new()
    }
}

impl QueueArrival {
    /// A tracker that treats the queue as empty until it sees otherwise,
    /// so the first non-empty snapshot is an arrival.
    pub fn new() -> Self {
        Self { was_empty: true }
    }

    /// Feed one snapshot. True when it is the first non-empty one after
    /// an empty one.
    pub fn observe(&mut self, snapshot: &[InstallRequestView]) -> bool {
        let is_empty = snapshot.is_empty();
        let arrived = self.was_empty && !is_empty;
        self.was_empty = is_empty;
        arrived
    }

    /// Wait on `snapshots` until the next arrival. The snapshot a
    /// receiver holds when this is called counts, so a window opened
    /// while requests wait sees an arrival at once. `None` when the
    /// queue is gone.
    pub async fn next(
        &mut self,
        snapshots: &mut watch::Receiver<Vec<InstallRequestView>>,
    ) -> Option<()> {
        loop {
            if self.observe(&snapshots.borrow_and_update()) {
                return Some(());
            }
            snapshots.changed().await.ok()?;
        }
    }
}

#[cfg(test)]
#[path = "arrival_tests.rs"]
mod tests;
