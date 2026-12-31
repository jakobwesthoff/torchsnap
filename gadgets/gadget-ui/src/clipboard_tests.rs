// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

type Queue = CopyQueue<&'static str, &'static str>;

fn both() -> BTreeSet<&'static str> {
    BTreeSet::from(["a", "b"])
}

fn only(subscriber: &'static str) -> BTreeSet<&'static str> {
    BTreeSet::from([subscriber])
}

#[test]
fn file_paths_are_separated_by_a_nul_byte() {
    assert_eq!(encode_paths(&["/a b", "/ü"]), "/a b\0/ü".as_bytes());
    assert_eq!(encode_paths(&["/a"]), b"/a");
}

#[test]
fn a_copy_stays_until_the_last_subscriber_has_taken_it() {
    let mut queue = Queue::default();
    queue.push("first", 1, both());

    assert_eq!(queue.take(&"a"), Some("first"));
    assert_eq!(queue.take(&"a"), None);
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take(&"b"), Some("first"));
    assert_eq!(queue.len(), 0);
}

#[test]
fn copies_are_taken_oldest_first() {
    let mut queue = Queue::default();
    queue.push("first", 1, only("a"));
    queue.push("second", 1, only("a"));

    assert_eq!(queue.take(&"a"), Some("first"));
    assert_eq!(queue.take(&"a"), Some("second"));
    assert_eq!(queue.take(&"a"), None);
}

#[test]
fn a_copy_nobody_needs_is_not_kept() {
    let mut queue = Queue::default();
    queue.push("unheard", 1, BTreeSet::new());

    assert_eq!(queue.len(), 0);
}

#[test]
fn a_settled_copy_is_gone_and_a_newer_one_stays() {
    let mut queue = Queue::default();
    let first = queue.push("first", 1, only("a")).number;
    queue.push("second", 1, only("a"));

    queue.settle(&"a", first);

    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take(&"a"), Some("second"));
}

#[test]
fn settling_for_one_subscriber_keeps_the_copy_for_the_other() {
    let mut queue = Queue::default();
    let number = queue.push("first", 1, both()).number;

    queue.settle(&"a", number);

    assert_eq!(queue.take(&"a"), None);
    assert_eq!(queue.take(&"b"), Some("first"));
}

#[test]
fn a_subscriber_that_leaves_frees_what_only_it_needed() {
    let mut queue = Queue::default();
    queue.push("shared", 1, both());
    queue.push("its own", 1, only("a"));

    queue.leave(&"a");

    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take(&"a"), None);
    assert_eq!(queue.take(&"b"), Some("shared"));
}

const BOUND: u64 = MAX_CHANGE_BYTES;

#[test]
fn copies_of_exactly_the_bound_all_stay() {
    let mut queue = Queue::default();
    queue.push("half", BOUND / 2, only("a"));
    let pushed = queue.push("other half", BOUND / 2, only("a"));

    assert!(pushed.missed_by.is_empty());
    assert_eq!(queue.len(), 2);
}

#[test]
fn too_many_bytes_drop_as_many_of_the_oldest_as_needed() {
    let mut queue = Queue::default();
    queue.push("first", BOUND / 4, both());
    queue.push("second", BOUND / 4, both());
    queue.push("third", BOUND / 4, only("a"));
    assert_eq!(queue.take(&"a"), Some("first"));

    let pushed = queue.push("large", BOUND / 2 + 1, only("a"));

    // The first had been taken by `a`, so only `b` misses it.
    assert_eq!(pushed.missed_by, [only("b"), both()]);
    assert_eq!(queue.take(&"a"), Some("third"));
    assert_eq!(queue.take(&"a"), Some("large"));
    assert_eq!(queue.take(&"b"), None);
}

#[test]
fn a_newest_copy_that_fills_the_bound_alone_stays() {
    let mut queue = Queue::default();
    queue.push("small", 1, only("a"));
    let pushed = queue.push("whole", BOUND, only("a"));

    assert_eq!(pushed.missed_by, [only("a")]);
    assert_eq!(queue.take(&"a"), Some("whole"));
}

#[test]
fn many_small_copies_all_stay() {
    let mut queue = Queue::default();
    for _ in 0..1000 {
        queue.push("small", 1, only("a"));
    }

    assert_eq!(queue.len(), 1000);
}

#[test]
fn numbers_grow_also_after_the_queue_was_empty() {
    let mut queue = Queue::default();
    let first = queue.push("first", 1, only("a")).number;
    queue.take(&"a");
    let second = queue.push("second", 1, only("a")).number;
    let unheard = queue.push("unheard", 1, BTreeSet::new()).number;

    assert!(first < second && second < unheard);
}
