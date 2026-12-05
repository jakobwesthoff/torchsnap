// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A watcher that counts its calls, and what a call read back.
fn counting(fake: &Fake) -> (Arc<AtomicUsize>, Arc<dyn Fn() + Send + Sync>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let reader = fake.clone();
    let watcher: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        // Reading inside the call proves the lock is free and the new
        // value is already visible.
        assert!(reader.reduce_motion());
        seen.fetch_add(1, Ordering::SeqCst);
    });
    (calls, watcher)
}

#[test]
fn a_change_reaches_the_registered_watcher() {
    let fake = Fake::new();
    let (calls, watcher) = counting(&fake);
    fake.watch_reduce_motion(watcher);
    fake.set_reduce_motion(true);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        fake.calls(),
        ["SystemAppearance::watch_reduce_motion"],
        "the registration is recorded"
    );
}

#[test]
fn watching_again_replaces_the_watcher() {
    let fake = Fake::new();
    let (first, first_watcher) = counting(&fake);
    let (second, second_watcher) = counting(&fake);
    fake.watch_reduce_motion(first_watcher);
    fake.watch_reduce_motion(second_watcher);
    fake.set_reduce_motion(true);
    assert_eq!(first.load(Ordering::SeqCst), 0);
    assert_eq!(second.load(Ordering::SeqCst), 1);
}

#[test]
fn a_change_without_a_watcher_only_stores_the_value() {
    let fake = Fake::new();
    fake.set_reduce_motion(true);
    assert!(fake.reduce_motion());
    fake.set_reduce_motion(false);
    assert!(!fake.reduce_motion());
}
