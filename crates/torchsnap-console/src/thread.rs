// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The thread key: what ties the records of one long-lived thing together
//! across the calls that wrote them (ADR 0120).
//!
//! An operation number names one call. A thread names the thing that many
//! calls belong to: a request, a view session, an install. A record can be
//! in any number of threads, and the console filters by one of them.

use std::fmt::{self, Write as _};

use torchsnap_base::search::LazyText;

/// The longest id a thread key written through the `log` crate may have. A
/// key made in code is cut to it when the record is stored.
pub const MAX_THREAD_ID_BYTES: usize = 128;

/// What a thread is a thread of.
///
/// The set is closed on purpose and grows with its producers: a producer
/// that needs a thread of a new kind adds a variant here, and
/// [`ThreadKind::ALL`] and [`ThreadKind::name`] with it. That is the
/// intended way, not a gap. A kind is what keeps `request:12` and
/// `session:12` apart, so counters of different producers never collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThreadKind {
    /// A gadget request from the host to the guest, by its request number.
    Request,
    /// One open view of a gadget, by its session number.
    Session,
    /// One install job, by its request id.
    Install,
    /// One update check, download and install run.
    Update,
    /// One timer of a gadget.
    Timer,
    /// One scheduled task of a gadget.
    Task,
    /// One database migration.
    Migration,
}

impl ThreadKind {
    pub const ALL: [ThreadKind; 7] = [
        ThreadKind::Request,
        ThreadKind::Session,
        ThreadKind::Install,
        ThreadKind::Update,
        ThreadKind::Timer,
        ThreadKind::Task,
        ThreadKind::Migration,
    ];

    /// The word before the colon of `kind:id`.
    pub fn name(self) -> &'static str {
        match self {
            ThreadKind::Request => "request",
            ThreadKind::Session => "session",
            ThreadKind::Install => "install",
            ThreadKind::Update => "update",
            ThreadKind::Timer => "timer",
            ThreadKind::Task => "task",
            ThreadKind::Migration => "migration",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// A thread a record belongs to: a kind and an id, written `kind:id`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThreadKey {
    pub kind: ThreadKind,
    pub id: String,
}

impl ThreadKey {
    pub fn new(kind: ThreadKind, id: impl fmt::Display) -> Self {
        Self {
            kind,
            id: id.to_string(),
        }
    }

    /// The key `text` spells as `kind:id`, or `None` when it is not one: an
    /// unknown kind, no colon, or an id that is empty, longer than
    /// [`MAX_THREAD_ID_BYTES`] or holds whitespace, a control character or a
    /// comma. The id may hold further colons.
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, id) = text.split_once(':')?;
        let valid_id = !id.is_empty()
            && id.len() <= MAX_THREAD_ID_BYTES
            && !id
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == ',');
        valid_id.then_some(())?;
        Some(Self {
            kind: ThreadKind::from_name(kind)?,
            id: id.to_owned(),
        })
    }

    /// The keys of a comma-separated list such as `request:12,session:3`,
    /// each trimmed and repeated keys kept once. One part that is no key
    /// makes the whole text no list, so a value is never half taken.
    pub fn parse_list(text: &str) -> Option<Vec<Self>> {
        let mut keys: Vec<Self> = Vec::new();
        for part in text.split(',') {
            let key = Self::parse(part.trim())?;
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        Some(keys)
    }
}

impl ThreadKey {
    /// What the key counts against the buffer's byte bound: its text.
    pub(super) fn payload_bytes(&self) -> usize {
        self.kind.name().len() + ":".len() + self.id.len()
    }
}

impl fmt::Display for ThreadKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.name(), self.id)
    }
}

/// A thread is searched as its `kind:id` text.
impl LazyText for ThreadKey {
    fn write(&self, out: &mut String) {
        write!(out, "{self}").expect("writing to a String cannot fail");
    }
}

#[cfg(test)]
#[path = "thread_tests.rs"]
mod tests;
