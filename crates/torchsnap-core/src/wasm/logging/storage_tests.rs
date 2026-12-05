// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::SystemTime;

use super::*;
use crate::wasm::logging::{LogItemKind, LogLevel, LogSource};

/// Helper to create a log item with a given seq number.
fn item(seq: u64) -> LogItem {
    LogItem {
        seq,
        timestamp: SystemTime::now(),
        source: LogSource::Host,
        kind: LogItemKind::Message {
            level: LogLevel::Info,
            message: format!("msg-{seq}"),
            metadata: vec![],
            span_id: None,
        },
    }
}

#[test]
fn push_and_len() {
    let mut storage = RingBufferStorage::new(5);
    assert!(storage.is_empty());

    storage.push(item(1));
    storage.push(item(2));
    assert_eq!(storage.len(), 2);
    assert_eq!(storage.total_pushed(), 2);
}

#[test]
fn eviction_at_capacity() {
    let mut storage = RingBufferStorage::new(3);

    storage.push(item(1));
    storage.push(item(2));
    storage.push(item(3));
    assert_eq!(storage.len(), 3);

    // Pushing a 4th item evicts the oldest (seq=1).
    storage.push(item(4));
    assert_eq!(storage.len(), 3);
    assert_eq!(storage.total_pushed(), 4);

    let all = storage.tail(10);
    let seqs: Vec<u64> = all.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![2, 3, 4]);
}

#[test]
fn entries_after_basic() {
    let mut storage = RingBufferStorage::new(10);
    for i in 1..=5 {
        storage.push(item(i));
    }

    // Everything after seq 0 — should return all items.
    let result = storage.entries_after(0, 100);
    assert_eq!(result.len(), 5);

    // Everything after seq 3 — should return seq 4 and 5.
    let result = storage.entries_after(3, 100);
    let seqs: Vec<u64> = result.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![4, 5]);

    // Everything after seq 5 — should return nothing.
    let result = storage.entries_after(5, 100);
    assert!(result.is_empty());
}

#[test]
fn entries_after_with_limit() {
    let mut storage = RingBufferStorage::new(10);
    for i in 1..=5 {
        storage.push(item(i));
    }

    let result = storage.entries_after(0, 2);
    let seqs: Vec<u64> = result.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![1, 2]);
}

#[test]
fn entries_after_with_eviction() {
    let mut storage = RingBufferStorage::new(3);
    for i in 1..=5 {
        storage.push(item(i));
    }

    // Buffer contains [3, 4, 5]. Asking for items after
    // seq 1 (which was evicted) should return everything
    // still in the buffer.
    let result = storage.entries_after(1, 100);
    let seqs: Vec<u64> = result.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![3, 4, 5]);

    // Asking for items after seq 3 should return [4, 5].
    let result = storage.entries_after(3, 100);
    let seqs: Vec<u64> = result.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![4, 5]);
}

#[test]
fn tail_returns_most_recent() {
    let mut storage = RingBufferStorage::new(10);
    for i in 1..=5 {
        storage.push(item(i));
    }

    let result = storage.tail(3);
    let seqs: Vec<u64> = result.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![3, 4, 5]);
}

#[test]
fn tail_more_than_available() {
    let mut storage = RingBufferStorage::new(10);
    storage.push(item(1));
    storage.push(item(2));

    let result = storage.tail(100);
    assert_eq!(result.len(), 2);
}

#[test]
fn clear_empties_buffer() {
    let mut storage = RingBufferStorage::new(10);
    for i in 1..=5 {
        storage.push(item(i));
    }

    storage.clear();
    assert!(storage.is_empty());
    // total_pushed is not reset by clear — it's a lifetime
    // counter for dropped-message accounting.
    assert_eq!(storage.total_pushed(), 5);
}

#[test]
fn default_capacity() {
    let storage = RingBufferStorage::default();
    assert_eq!(storage.capacity, DEFAULT_RING_BUFFER_CAPACITY);
}
