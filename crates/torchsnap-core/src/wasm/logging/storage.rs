// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Log Storage
//
// Trait-based log storage with a ring buffer implementation.
// The ring buffer uses a VecDeque with a fixed capacity —
// oldest items are evicted when full.
//
// The `seq` field on each LogItem is monotonically increasing,
// which enables O(log n) binary search in `entries_after`.
// =========================================================

use std::collections::VecDeque;

use super::{DEFAULT_RING_BUFFER_CAPACITY, LogItem};

// =========================================================
// LogStorage Trait
// =========================================================

/// Abstraction over log item storage backends.
///
/// Implementations must maintain items in `seq` order
/// (ascending). The `seq` field is assigned before `push`
/// is called.
pub trait LogStorage: Send + Sync {
    /// Append an item. If at capacity, the oldest item is
    /// evicted.
    fn push(&mut self, item: LogItem);

    /// Return items with `seq > after_seq`, up to `limit`.
    fn entries_after(&self, after_seq: u64, limit: usize) -> Vec<LogItem>;

    /// Return the most recent `count` items.
    // Sibling of `entries_after` above, which the devtools log query
    // command (`wasm::logging::commands`) calls; `tail` is exercised only
    // by this crate's tests.
    #[allow(dead_code)]
    fn tail(&self, count: usize) -> Vec<LogItem>;

    /// Remove all stored items.
    fn clear(&mut self);

    /// Number of items currently stored.
    fn len(&self) -> usize;

    /// Whether the storage is empty.
    // Default impl built on `len` above; exercised only by this crate's
    // tests.
    #[allow(dead_code)]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Total number of items ever pushed, including those
    /// that have been evicted.
    fn total_pushed(&self) -> u64;
}

// =========================================================
// Ring Buffer Storage
// =========================================================

/// Fixed-capacity circular buffer backed by `VecDeque`.
///
/// When the buffer is full, the oldest item is evicted on
/// each push. All items are kept in `seq` order, enabling
/// binary search for `entries_after`.
pub struct RingBufferStorage {
    buffer: VecDeque<LogItem>,
    capacity: usize,
    total_pushed: u64,
}

impl RingBufferStorage {
    /// Create a new ring buffer with the given capacity.
    pub fn new(capacity: usize) -> Self {
        Self {
            buffer: VecDeque::with_capacity(capacity),
            capacity,
            total_pushed: 0,
        }
    }

    /// Binary search for the position of the first item with
    /// `seq > target_seq`. Returns the index to start reading
    /// from, or `buffer.len()` if no such item exists.
    fn search_after(&self, target_seq: u64) -> usize {
        // The seq values are monotonically increasing, so we
        // can use partition_point (binary search) to find the
        // first item exceeding the target.
        self.buffer.partition_point(|item| item.seq <= target_seq)
    }
}

impl Default for RingBufferStorage {
    fn default() -> Self {
        Self::new(DEFAULT_RING_BUFFER_CAPACITY)
    }
}

impl LogStorage for RingBufferStorage {
    fn push(&mut self, item: LogItem) {
        if self.buffer.len() >= self.capacity {
            self.buffer.pop_front();
        }
        self.buffer.push_back(item);
        self.total_pushed += 1;
    }

    fn entries_after(&self, after_seq: u64, limit: usize) -> Vec<LogItem> {
        let start = self.search_after(after_seq);
        self.buffer
            .iter()
            .skip(start)
            .take(limit)
            .cloned()
            .collect()
    }

    fn tail(&self, count: usize) -> Vec<LogItem> {
        let skip = self.buffer.len().saturating_sub(count);
        self.buffer.iter().skip(skip).cloned().collect()
    }

    fn clear(&mut self) {
        self.buffer.clear();
    }

    fn len(&self) -> usize {
        self.buffer.len()
    }

    fn total_pushed(&self) -> u64 {
        self.total_pushed
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
