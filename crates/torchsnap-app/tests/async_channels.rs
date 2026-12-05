// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Probe for awaiting tokio `watch` and `broadcast` receivers from a GPUI
//! foreground task. No tokio runtime exists in these tests: if the
//! receivers needed one to `recv`, they would panic here.

use std::sync::mpsc;
use std::thread;

use gpui::TestAppContext;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};

/// Real threads cannot be driven by the deterministic test scheduler, so
/// the executor has to be told it may sleep until a wake-up arrives.
///
/// The sender waits for the task's acknowledgement after each value, so
/// `watch`, which keeps only the latest value, never has two to coalesce.
#[gpui::test]
async fn each_watch_value_from_a_std_thread_reaches_a_foreground_task(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (tx, mut rx) = watch::channel(0u32);
    let (ack_tx, ack_rx) = mpsc::channel::<()>();

    let task = cx.spawn(async move |_| {
        let mut seen = Vec::new();
        while rx.changed().await.is_ok() {
            seen.push(*rx.borrow_and_update());
            ack_tx
                .send(())
                .expect("the sender thread waits for the ack");
            if seen.len() == 3 {
                break;
            }
        }
        seen
    });

    #[expect(
        clippy::disallowed_methods,
        reason = "a foreign thread stands in for core's tokio sender and waits for the task"
    )]
    thread::spawn(move || {
        for value in 1..=3u32 {
            tx.send(value).expect("receiver is alive");
            ack_rx.recv().expect("the task is alive");
        }
    });

    assert_eq!(task.await, vec![1, 2, 3]);
}

/// Values sent back to back may coalesce, which is the `watch` contract.
/// What must hold is the order and that the last value is never lost.
#[gpui::test]
async fn the_last_watch_value_from_a_std_thread_wins(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (tx, mut rx) = watch::channel(0u32);

    let task = cx.spawn(async move |_| {
        let mut seen = Vec::new();
        while rx.changed().await.is_ok() {
            let value = *rx.borrow_and_update();
            seen.push(value);
            if value == 3 {
                break;
            }
        }
        seen
    });

    thread::spawn(move || {
        for value in 1..=3u32 {
            tx.send(value).expect("receiver is alive");
        }
    });

    let seen = task.await;
    assert_eq!(
        seen.last(),
        Some(&3),
        "the last value is delivered: {seen:?}"
    );
    assert!(
        seen.windows(2).all(|pair| pair[0] < pair[1]),
        "values arrive in order: {seen:?}"
    );
}

#[gpui::test]
async fn broadcast_values_from_a_std_thread_reach_a_foreground_task(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (tx, mut rx) = broadcast::channel::<u32>(8);

    let task = cx.spawn(async move |_| {
        let mut seen = Vec::new();
        while let Ok(value) = rx.recv().await {
            seen.push(value);
        }
        seen
    });

    thread::spawn(move || {
        for value in 0..5u32 {
            tx.send(value).expect("receiver is alive");
        }
        // Dropping the sender closes the channel and ends the task loop.
    });

    assert_eq!(task.await, vec![0, 1, 2, 3, 4]);
}

/// Without `allow_parking`, `run_until_parked` returns as soon as no task
/// is runnable, even while a thread has yet to send. A value sent before
/// the call is picked up, one sent after it is not.
#[gpui::test]
async fn run_until_parked_sees_only_values_already_sent(cx: &mut TestAppContext) {
    let (tx, mut rx) = watch::channel(0u32);
    let task = cx.spawn(async move |_| {
        rx.changed().await.expect("sender is alive");
        *rx.borrow_and_update()
    });

    cx.run_until_parked();
    assert!(!task_finished(&task), "nothing sent yet");

    tx.send(7).expect("receiver is alive");
    cx.run_until_parked();
    assert!(
        task_finished(&task),
        "wake-up from the sending side runs the task"
    );
    assert_eq!(task.await, 7);
}

fn task_finished<T>(task: &gpui::Task<T>) -> bool {
    task.is_ready()
}

#[gpui::test]
async fn a_lagging_broadcast_receiver_reports_lagged_then_continues(cx: &mut TestAppContext) {
    // Capacity 2: sending 5 values before the task runs overwrites the
    // three oldest.
    let (tx, mut rx) = broadcast::channel::<u32>(2);
    for value in 0..5u32 {
        tx.send(value).expect("receiver is alive");
    }

    let task = cx.spawn(async move |_| {
        let mut events = Vec::new();
        loop {
            match rx.recv().await {
                Ok(value) => events.push(Ok(value)),
                Err(RecvError::Lagged(missed)) => events.push(Err(missed)),
                Err(RecvError::Closed) => break,
            }
        }
        events
    });
    drop(tx);

    cx.run_until_parked();
    assert_eq!(task.await, vec![Err(3), Ok(3), Ok(4)]);
}
