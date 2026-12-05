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
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::gadget_install::intake::InstallOrigin;
    use crate::gadget_install::queue::RequestStateView;

    fn request(id: &str) -> InstallRequestView {
        InstallRequestView {
            id: id.to_string(),
            origin: InstallOrigin::OsOpenFile,
            source_path: format!("/tmp/{id}.torchsnap"),
            state: RequestStateView::Staging,
        }
    }

    #[test]
    fn fires_for_requests_that_wait_at_the_first_look() {
        let mut arrival = QueueArrival::new();

        assert!(arrival.observe(&[request("r1")]));
    }

    #[test]
    fn stays_quiet_for_an_empty_queue() {
        let mut arrival = QueueArrival::new();

        assert!(!arrival.observe(&[]));
        assert!(!arrival.observe(&[]));
    }

    #[test]
    fn fires_once_per_empty_to_non_empty_transition() {
        let mut arrival = QueueArrival::new();

        assert!(arrival.observe(&[request("r1")]));
        // Still non-empty: the user may have navigated away on purpose.
        assert!(!arrival.observe(&[request("r1"), request("r2")]));
        assert!(!arrival.observe(&[request("r1"), request("r2")]));

        assert!(!arrival.observe(&[]));
        assert!(arrival.observe(&[request("r3")]));
    }

    #[tokio::test]
    async fn next_returns_at_once_when_requests_already_wait() {
        let (tx, mut rx) = watch::channel(vec![request("r1")]);
        let mut arrival = QueueArrival::new();

        let got = tokio::time::timeout(Duration::from_secs(5), arrival.next(&mut rx)).await;

        assert_eq!(got, Ok(Some(())));
        drop(tx);
    }

    #[tokio::test]
    async fn next_waits_for_the_queue_to_fill_and_ends_when_it_is_gone() {
        let (tx, mut rx) = watch::channel(Vec::new());
        let mut arrival = QueueArrival::new();

        tx.send_replace(vec![request("r1")]);
        assert_eq!(arrival.next(&mut rx).await, Some(()));

        // Growing or emptying is not an arrival; only the refill after
        // an observed empty queue is. A receiver sees the latest value
        // only, so each step waits until `next` has looked at it.
        let quiet = Duration::from_millis(50);
        tx.send_replace(vec![request("r1"), request("r2")]);
        assert!(
            tokio::time::timeout(quiet, arrival.next(&mut rx))
                .await
                .is_err()
        );
        tx.send_replace(Vec::new());
        assert!(
            tokio::time::timeout(quiet, arrival.next(&mut rx))
                .await
                .is_err()
        );
        tx.send_replace(vec![request("r3")]);
        assert_eq!(arrival.next(&mut rx).await, Some(()));

        drop(tx);
        assert_eq!(arrival.next(&mut rx).await, None);
    }
}
