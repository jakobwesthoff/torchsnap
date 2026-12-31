// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the host and the SDK's test fake agree on about the clipboard: the
//! formats of a copy, how a list of files is written and which copies wait
//! for whom.

use std::collections::{BTreeSet, VecDeque};

use crate::limits::MAX_CHANGE_BYTES;

/// One format the clipboard holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipFormat {
    Text,
    Files,
    Html,
    Rtf,
    Image,
}

/// The content of a copy of files: the paths in UTF-8, separated by a NUL
/// byte, which no path holds.
pub fn encode_paths(paths: &[&str]) -> Vec<u8> {
    paths.join("\0").into_bytes()
}

/// The copies that wait until a subscriber has had its chance at them. One
/// queue holds them for all subscribers, so a copy several need is held
/// once, and it goes when the last of them is done with it.
///
/// `S` names a subscriber, `T` is the copy.
pub struct CopyQueue<S, T> {
    /// Oldest first.
    waiting: VecDeque<Waiting<S, T>>,
    last_number: u64,
}

struct Waiting<S, T> {
    number: u64,
    copy: T,
    bytes: u64,
    needed_by: BTreeSet<S>,
}

/// What [`CopyQueue::push`] did.
pub struct Pushed<S> {
    /// The number of the new copy. Numbers only grow.
    pub number: u64,
    /// For each copy that made room, who had not taken it.
    pub missed_by: Vec<BTreeSet<S>>,
}

impl<S, T> Default for CopyQueue<S, T> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            last_number: 0,
        }
    }
}

impl<S: Ord, T: Clone> CopyQueue<S, T> {
    /// Adds a copy of `bytes` bytes. While all waiting copies together are
    /// over [`MAX_CHANGE_BYTES`], the oldest goes, never the new one. A copy
    /// that nobody needs is not kept.
    pub fn push(&mut self, copy: T, bytes: u64, needed_by: BTreeSet<S>) -> Pushed<S> {
        self.last_number += 1;
        let number = self.last_number;
        let mut missed_by = Vec::new();
        if !needed_by.is_empty() {
            let mut total = bytes + self.waiting.iter().map(|one| one.bytes).sum::<u64>();
            while total > MAX_CHANGE_BYTES
                && let Some(oldest) = self.waiting.pop_front()
            {
                total -= oldest.bytes;
                missed_by.push(oldest.needed_by);
            }
            self.waiting.push_back(Waiting {
                number,
                copy,
                bytes,
                needed_by,
            });
        }
        Pushed { number, missed_by }
    }

    /// How many copies wait.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.waiting.len()
    }

    /// The oldest copy `subscriber` still needs.
    pub fn take(&mut self, subscriber: &S) -> Option<T> {
        let index = self
            .waiting
            .iter()
            .position(|one| one.needed_by.contains(subscriber))?;
        let waiting = &mut self.waiting[index];
        waiting.needed_by.remove(subscriber);
        if waiting.needed_by.is_empty() {
            self.waiting.remove(index).map(|one| one.copy)
        } else {
            Some(waiting.copy.clone())
        }
    }

    /// `subscriber` has had its chance at every copy up to number
    /// `through`.
    pub fn settle(&mut self, subscriber: &S, through: u64) {
        self.waiting.retain_mut(|one| {
            if one.number <= through {
                one.needed_by.remove(subscriber);
            }
            !one.needed_by.is_empty()
        });
    }

    /// `subscriber` left and needs no copy any more.
    pub fn leave(&mut self, subscriber: &S) {
        self.settle(subscriber, u64::MAX);
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
