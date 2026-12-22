// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::{ClipFormat, ContentOrigin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::time::Duration;

fn text_change(text: &str) -> ClipboardChange {
    ClipboardChange {
        formats: vec![(ClipFormat::Text, text.as_bytes().to_vec())],
        origin: ContentOrigin::default(),
    }
}

/// A delivery whose callback records every change it gets.
fn recording_delivery() -> (Delivery, Arc<Mutex<Vec<ClipboardChange>>>) {
    let received = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&received);
    let delivery = Delivery::new(Box::new(move |change| {
        sink.lock().expect("no test thread panics").push(change);
    }));
    (delivery, received)
}

#[test]
fn changes_arrive_in_order_and_unchanged() {
    let (delivery, received) = recording_delivery();
    delivery.deliver(1, text_change("first"));
    delivery.deliver(2, text_change("second"));
    assert_eq!(
        *received.lock().expect("no test thread panics"),
        [text_change("first"), text_change("second")]
    );
}

#[test]
fn an_older_change_after_a_newer_one_is_dropped() {
    let (delivery, received) = recording_delivery();
    delivery.deliver(2, text_change("newer text"));
    delivery.deliver(1, text_change("slow image"));
    assert_eq!(
        *received.lock().expect("no test thread panics"),
        [text_change("newer text")]
    );
}

#[test]
fn nothing_arrives_after_stop() {
    let (delivery, received) = recording_delivery();
    delivery.stop();
    delivery.deliver(1, text_change("late"));
    assert!(received.lock().expect("no test thread panics").is_empty());
}

#[test]
fn stop_waits_for_a_running_callback() {
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let returned = Arc::new(AtomicBool::new(false));

    let delivery = {
        let entered = Arc::clone(&entered);
        let release = Arc::clone(&release);
        let returned = Arc::clone(&returned);
        Arc::new(Delivery::new(Box::new(move |_change| {
            entered.wait();
            let (released, wake) = &*release;
            let mut released = released.lock().expect("no test thread panics");
            while !*released {
                released = wake.wait(released).expect("no test thread panics");
            }
            returned.store(true, Ordering::SeqCst);
        })))
    };

    let watch_thread = {
        let delivery = Arc::clone(&delivery);
        std::thread::spawn(move || delivery.deliver(1, text_change("running")))
    };
    entered.wait();

    let stopping = Arc::new(AtomicBool::new(false));
    let stop_thread = {
        let delivery = Arc::clone(&delivery);
        let stopping = Arc::clone(&stopping);
        let returned = Arc::clone(&returned);
        std::thread::spawn(move || {
            stopping.store(true, Ordering::SeqCst);
            delivery.stop();
            returned.load(Ordering::SeqCst)
        })
    };

    // Give the stop thread time to block on the callback before the
    // callback is released; the assertion holds in every order.
    while !stopping.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    let (released, wake) = &*release;
    let guard = released.lock().expect("no test thread panics");
    let (mut guard, _) = wake
        .wait_timeout(guard, Duration::from_millis(50))
        .expect("no test thread panics");
    *guard = true;
    wake.notify_all();
    drop(guard);

    watch_thread.join().expect("the callback returns");
    assert!(
        stop_thread.join().expect("stop returns"),
        "stop returned while the callback still ran"
    );
}
