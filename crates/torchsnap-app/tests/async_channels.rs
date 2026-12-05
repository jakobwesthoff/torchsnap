// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Probe for awaiting tokio `watch` and `broadcast` receivers from a GPUI
//! foreground task. No tokio runtime exists in these tests: if the
//! receivers needed one to `recv`, they would panic here.

use std::thread;
use std::time::Duration;

use gpui::TestAppContext;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};

/// Real threads cannot be driven by the deterministic test scheduler, so
/// the executor has to be told it may sleep until a wake-up arrives.
#[gpui::test]
async fn watch_values_from_a_std_thread_reach_a_foreground_task(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (tx, mut rx) = watch::channel(0u32);

    let task = cx.spawn(async move |_| {
        let mut seen = Vec::new();
        while rx.changed().await.is_ok() {
            seen.push(*rx.borrow_and_update());
            if seen.len() == 3 {
                break;
            }
        }
        seen
    });

    #[expect(
        clippy::disallowed_methods,
        reason = "a foreign thread stands in for core's tokio sender at a real pace"
    )]
    thread::spawn(move || {
        for value in 1..=3u32 {
            thread::sleep(Duration::from_millis(20));
            tx.send(value).expect("receiver is alive");
        }
    });

    // `watch` keeps only the latest value, so a slow task may skip some;
    // the sender sleeps between sends to make every value observable.
    assert_eq!(task.await, vec![1, 2, 3]);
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
