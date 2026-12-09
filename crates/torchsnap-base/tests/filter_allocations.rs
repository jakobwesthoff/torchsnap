// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Matching a record against the console's text filter allocates nothing
//! for a text that has non-ASCII characters, whichever the needle. The test
//! binary counts the allocations of the thread that matches through its own
//! global allocator. It is a binary of its own because a global allocator
//! is process-wide.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use torchsnap_base::console::{Level, Origin, Record, ThreadKey, ThreadKind, Value};
use torchsnap_base::search::CaselessNeedle;

/// The system allocator, counting the allocations of each thread.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count_one() {
    // A thread that is being torn down has no counter left to bump, and
    // the allocator must not panic then.
    match ALLOCATIONS.try_with(|count| count.set(count.get() + 1)) {
        Ok(()) | Err(_) => {}
    }
}

// SAFETY: every call is passed on to `System` unchanged; the wrapper only
// counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_one();
        // SAFETY: the caller's contract for `layout` is passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_one();
        // SAFETY: `ptr` came from `System` with `layout`, as the caller
        // guarantees.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The allocations `work` makes on this thread.
fn allocations_in(work: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    work();
    ALLOCATIONS.with(Cell::get) - before
}

fn record(message: &str) -> Record {
    Record::new(Level::Info, Origin::Host, "test.target", message)
}

#[test]
fn a_non_ascii_needle_searches_a_non_ascii_message_without_allocating() {
    let needle = CaselessNeedle::new("ÄNDERUNG").expect("not empty");
    let hit = record("eine größe Änderung");
    let miss = record("eine größe Anpassung");
    let mut scratch = String::new();
    let mut found = (false, false);
    let made = allocations_in(|| {
        found = (
            hit.matches(&needle, &mut scratch),
            miss.matches(&needle, &mut scratch),
        );
    });
    assert_eq!(found, (true, false));
    assert_eq!(made, 0);
}

#[test]
fn a_non_ascii_needle_searches_target_gadget_id_and_fields_without_allocating() {
    let needle = CaselessNeedle::new("ÖL").expect("not empty");
    let by_target = Record::new(Level::Info, Origin::Host, "gadget.Öl", "plain");
    let mut by_gadget = record("plain");
    by_gadget.gadget = Some("öl-preise".to_owned());
    let mut by_key = record("plain");
    by_key
        .fields
        .push(("Ölstand".into(), Value::Text("full".into())));
    let mut scratch = String::new();
    let mut found = [false; 3];
    let made = allocations_in(|| {
        for (slot, record) in found.iter_mut().zip([&by_target, &by_gadget, &by_key]) {
            *slot = record.matches(&needle, &mut scratch);
        }
    });
    assert_eq!(found, [true, true, true]);
    assert_eq!(made, 0);
}

#[test]
fn a_non_ascii_needle_searches_the_threads_without_allocating_once_the_scratch_is_big_enough() {
    let needle = CaselessNeedle::new("ÄPFEL").expect("not empty");
    let mut threaded = record("plain");
    threaded.threads = vec![
        ThreadKey::new(ThreadKind::Request, "12"),
        ThreadKey::new(ThreadKind::Install, "Äpfel"),
    ];
    let mut scratch = String::with_capacity(64);
    let mut found = false;
    let made = allocations_in(|| found = threaded.matches(&needle, &mut scratch));
    assert!(found);
    assert_eq!(made, 0);
}
