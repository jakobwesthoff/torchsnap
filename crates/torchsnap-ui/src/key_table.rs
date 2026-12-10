// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Key tables: the keys a crate binds, one row per key with a column per
//! operating system.
//!
//! A row names its keys with [`all`] when every system uses the same
//! keystroke, and with a chain of [`mac`] and [`linux`] when they differ.
//! A system the row has no key for leaves the action unbound there, so a
//! key that belongs to one platform's conventions binds only on it.
//!
//! The table builds GPUI bindings for a system passed in, not the host's,
//! so tests can check the keys of every system on any machine.

use std::any::TypeId;

use gpui::{Action, KeyBinding, OperatingSystem};

// =========================================================
// The keys of one row
// =========================================================

/// The keystroke of one row on each system, in GPUI's notation
/// (`cmd-c`, `shift-tab`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct Keys {
    mac: Option<&'static str>,
    linux: Option<&'static str>,
}

/// The same keystroke on every system.
pub const fn all(keys: &'static str) -> Keys {
    Keys {
        mac: Some(keys),
        linux: Some(keys),
    }
}

/// A keystroke on macOS only. Chain [`Keys::linux`] to give Linux its own.
pub const fn mac(keys: &'static str) -> Keys {
    Keys {
        mac: Some(keys),
        linux: None,
    }
}

/// A keystroke on Linux only. Chain [`Keys::mac`] to give macOS its own.
pub const fn linux(keys: &'static str) -> Keys {
    Keys {
        mac: None,
        linux: Some(keys),
    }
}

impl Keys {
    /// Adds the macOS keystroke. A row has one key per system, so setting
    /// it twice, or after [`all`], is a mistake in the table and panics.
    pub const fn mac(self, keys: &'static str) -> Keys {
        assert!(self.mac.is_none(), "the row already has a macOS key");
        Keys {
            mac: Some(keys),
            ..self
        }
    }

    /// Adds the Linux keystroke, under the rule of [`Keys::mac`].
    pub const fn linux(self, keys: &'static str) -> Keys {
        assert!(self.linux.is_none(), "the row already has a Linux key");
        Keys {
            linux: Some(keys),
            ..self
        }
    }

    /// The keystroke on `os`. Every system other than macOS takes the
    /// Linux column.
    pub fn on(self, os: OperatingSystem) -> Option<&'static str> {
        match os {
            OperatingSystem::Mac => self.mac,
            _ => self.linux,
        }
    }
}

// =========================================================
// The table
// =========================================================

/// Builds a row's binding from its keystroke on one system and its
/// context. The row keeps the action inside, so rows of different action
/// types share one list.
type MakeBinding = Box<dyn Fn(&'static str, Option<&str>) -> KeyBinding>;

struct Row {
    keys: Keys,
    action: TypeId,
    context: Option<String>,
    make: MakeBinding,
}

/// The rows of a crate's keys, in the order they are bound. Order matters
/// to GPUI: of two bindings at the same context depth, the later one wins.
#[derive(Default)]
#[must_use]
pub struct KeyTable {
    rows: Vec<Row>,
}

impl KeyTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a row that binds `keys` to `action` under `context`.
    pub fn bind<A: Action + Clone>(mut self, keys: Keys, action: A, context: Option<&str>) -> Self {
        self.rows.push(Row {
            keys,
            action: TypeId::of::<A>(),
            context: context.map(str::to_owned),
            make: Box::new(move |keystrokes, context| {
                KeyBinding::new(keystrokes, action.clone(), context)
            }),
        });
        self
    }

    /// The bindings of every row that has a key on `os`. Panics on a
    /// keystroke or context GPUI cannot parse, as `KeyBinding::new` does.
    pub fn bindings(&self, os: OperatingSystem) -> Vec<KeyBinding> {
        self.rows
            .iter()
            .filter_map(|row| {
                let keys = row.keys.on(os)?;
                Some((row.make)(keys, row.context.as_deref()))
            })
            .collect()
    }

    /// The keystroke the first row of action `A` has on `os`, for UI that
    /// shows the key next to what it does.
    pub fn key_of<A: Action>(&self, os: OperatingSystem) -> Option<&'static str> {
        self.rows
            .iter()
            .filter(|row| row.action == TypeId::of::<A>())
            .find_map(|row| row.keys.on(os))
    }

    /// Adds `condition` to the context of the row that binds `keys` to
    /// action `A`, so a component's key gives way where the app binds the
    /// same key for something else. Panics when no row matches: a
    /// narrowing that silently stopped applying would let the component's
    /// key take over again.
    pub fn narrow<A: Action>(mut self, keys: Keys, condition: &str) -> Self {
        let mut narrowed = false;
        for row in self
            .rows
            .iter_mut()
            .filter(|row| row.action == TypeId::of::<A>() && row.keys == keys)
        {
            row.context = Some(match row.context.take() {
                Some(context) => format!("{context} && {condition}"),
                None => condition.to_owned(),
            });
            narrowed = true;
        }
        assert!(narrowed, "the narrowing to `{condition}` narrows no row");
        self
    }

    /// The rows of `other` after this table's.
    pub fn append(mut self, other: KeyTable) -> Self {
        self.rows.extend(other.rows);
        self
    }
}

#[cfg(test)]
#[path = "key_table_tests.rs"]
mod tests;
