// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Searching an item allocates nothing for a text that has non-ASCII
//! characters, whichever the needle. The test binary counts the allocations
//! of the thread that matches through its own global allocator. It is a
//! binary of its own because a global allocator is process-wide.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use torchsnap_base::search::{CaselessNeedle, FieldValue, Haystack, Searchable};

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

/// An item with a message and fields of text.
struct Entry {
    message: String,
    fields: Vec<(String, String)>,
}

impl Searchable for Entry {
    fn haystacks(&self) -> impl Iterator<Item = Haystack<'_>> {
        std::iter::once(Haystack::Text(&self.message)).chain(self.fields.iter().map(
            |(key, value)| Haystack::Field {
                key,
                value: FieldValue::Text(value),
            },
        ))
    }
}

fn entry(message: &str) -> Entry {
    Entry {
        message: message.to_owned(),
        fields: Vec::new(),
    }
}

#[test]
fn a_non_ascii_needle_searches_a_non_ascii_message_without_allocating() {
    let needle = CaselessNeedle::new("ÄNDERUNG").expect("not empty");
    let hit = entry("eine größe Änderung");
    let miss = entry("eine größe Anpassung");
    let mut scratch = String::new();
    let mut found = (false, false);
    let made = allocations_in(|| {
        found = (
            needle.matches(&hit, &mut scratch),
            needle.matches(&miss, &mut scratch),
        );
    });
    assert_eq!(found, (true, false));
    assert_eq!(made, 0);
}

#[test]
fn a_non_ascii_needle_searches_the_keys_and_values_of_fields_without_allocating() {
    let needle = CaselessNeedle::new("ÖL").expect("not empty");
    let mut by_key = entry("plain");
    by_key.fields.push(("Ölstand".into(), "full".into()));
    let mut by_value = entry("plain");
    by_value.fields.push(("level".into(), "Öl".into()));
    let mut across = entry("plain");
    across.fields.push(("öl".into(), "öl".into()));
    let mut scratch = String::new();
    let mut found = [false; 3];
    let made = allocations_in(|| {
        for (slot, item) in found.iter_mut().zip([&by_key, &by_value, &across]) {
            *slot = needle.matches(item, &mut scratch);
        }
    });
    assert_eq!(found, [true, true, true]);
    assert_eq!(made, 0);
}
