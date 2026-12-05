// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
