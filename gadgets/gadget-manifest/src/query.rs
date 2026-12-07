// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[query]`: how the host asks the gadget for results.

use serde::Deserialize;

/// The `[query]` table.
///
/// ```toml
/// [query]
/// root = false
/// ```
///
/// A gadget that answers only through its prefixes and views sets
/// `root = false`, so the host does not ask it on every keystroke of the
/// root search. A missing table or key is `root = true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryDef {
    /// Whether the root search, which runs without a prefix, asks the
    /// gadget.
    #[serde(default = "answers_the_root_by_default")]
    pub root: bool,
}

fn answers_the_root_by_default() -> bool {
    true
}

impl Default for QueryDef {
    fn default() -> Self {
        Self {
            root: answers_the_root_by_default(),
        }
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
