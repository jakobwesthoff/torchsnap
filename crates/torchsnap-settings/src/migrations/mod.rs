// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings migrations
//
// A `settings.json` written by an older Torchsnap holds keys under names
// the app no longer reads. Each routine in this folder upgrades the keys
// of one released version, and `run_all` runs them over the entries of
// the file before the store serves a single read. Nothing else in the
// store knows an old key.
//
// A routine lives in its own file, named by the version it upgrades from
// and what it renames. Removing one is deleting its file, its `mod` line
// and its line in `MIGRATIONS`.
// =========================================================

use std::collections::BTreeMap;

use serde_json::Value;

mod gadget_keys_0_16;
mod host_keys_0_16;

pub(crate) type Entries = BTreeMap<String, Value>;

/// One upgrade of the entries of a settings file.
struct Migration {
    /// Names the routine in the log.
    name: &'static str,
    /// Rewrites the entries in place and says whether it changed any.
    /// A routine must leave entries that are already migrated alone, as
    /// every file read runs every routine.
    run: fn(&mut Entries) -> bool,
}

/// The routines in the order they run.
const MIGRATIONS: &[Migration] = &[
    Migration {
        name: "host_keys_0_16",
        run: host_keys_0_16::run,
    },
    Migration {
        name: "gadget_keys_0_16",
        run: gadget_keys_0_16::run,
    },
];

/// Runs every routine over `entries` and returns the names of the ones
/// that changed something.
pub(crate) fn run_all(entries: &mut Entries) -> Vec<&'static str> {
    MIGRATIONS
        .iter()
        .filter(|migration| (migration.run)(entries))
        .map(|migration| migration.name)
        .collect()
}

/// Moves the value of `old` to `new`. When `new` already holds a value the
/// user set after an earlier migration, that value stays and `old` is
/// dropped. True when `old` was present.
fn rename_key(entries: &mut Entries, old: &str, new: &str) -> bool {
    let Some(value) = entries.remove(old) else {
        return false;
    };
    entries.entry(new.to_owned()).or_insert(value);
    true
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
