// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Delivery, Watched};

/// Counts the callback's calls.
fn counter(watched: &Watched<String>) -> Arc<AtomicUsize> {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    watched.watch(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    calls
}

#[test]
fn a_value_starts_at_its_default_and_pending() {
    let (watched, _setter) = Watched::new("hicolor".to_owned());
    assert_eq!(watched.get(), "hicolor");
    assert_eq!(watched.delivery(), Delivery::Pending);
}

#[test]
fn an_answer_sets_the_value_and_ready() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    setter.deliver("Adwaita".to_owned());
    assert_eq!(watched.get(), "Adwaita");
    assert_eq!(watched.delivery(), Delivery::Ready);
}

#[test]
fn a_missing_service_keeps_the_default_and_says_so() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    setter.unavailable();
    assert_eq!(watched.get(), "hicolor");
    assert_eq!(watched.delivery(), Delivery::Unavailable);
}

#[test]
fn every_clone_sees_the_same_value() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    let other = watched.clone();
    setter.deliver("Papirus".to_owned());
    assert_eq!(other.get(), "Papirus");
}

#[test]
fn the_callback_runs_after_each_change_and_reads_the_new_value() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let reader = watched.clone();
    let recorded = Arc::clone(&seen);
    watched.watch(Arc::new(move || {
        recorded
            .lock()
            .expect("not poisoned")
            .push((reader.get(), reader.delivery()));
    }));

    setter.deliver("Adwaita".to_owned());
    setter.deliver("Papirus".to_owned());

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        [
            ("Adwaita".to_owned(), Delivery::Ready),
            ("Papirus".to_owned(), Delivery::Ready),
        ]
    );
}

#[test]
fn an_answer_that_changes_nothing_calls_nobody() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    let calls = counter(&watched);

    setter.deliver("Adwaita".to_owned());
    setter.deliver("Adwaita".to_owned());
    setter.unavailable();
    setter.unavailable();

    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn the_default_delivered_as_the_answer_is_a_change_of_the_delivery() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    let calls = counter(&watched);

    setter.deliver("hicolor".to_owned());

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(watched.delivery(), Delivery::Ready);
}

#[test]
fn a_later_callback_replaces_the_earlier_one() {
    let (watched, setter) = Watched::new("hicolor".to_owned());
    let first = counter(&watched);
    let second = counter(&watched);

    setter.deliver("Adwaita".to_owned());

    assert_eq!(first.load(Ordering::SeqCst), 0);
    assert_eq!(second.load(Ordering::SeqCst), 1);
}
