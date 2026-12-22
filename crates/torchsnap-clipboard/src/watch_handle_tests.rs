// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn only_the_drop_stops_the_watch_and_only_once() {
    let stops = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&stops);
    let handle = WatchHandle::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(stops.load(Ordering::SeqCst), 0);
    drop(handle);
    assert_eq!(stops.load(Ordering::SeqCst), 1);
}
