// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a search and a call of it stand among the others.

/// Identifies one search of the host, which passes it back with every
/// answer to that search. A later search has a greater generation.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchGeneration(u64);

impl SearchGeneration {
    /// The generation of the search after this one. The default comes
    /// before the first search.
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// Where a call of a gadget's `search` stands among the searches of the
/// host, so a gadget that answers one call at a time can skip a call that a
/// newer one overtook. The later call compares as greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchOrder {
    /// The search the call is made for.
    pub generation: SearchGeneration,
    /// Orders the calls of one generation: the keystroke search before its
    /// refreshes, and two refreshes by when the host made them.
    pub sequence: u64,
}

#[cfg(any(test, feature = "test-support"))]
impl SearchOrder {
    /// The order of the first search of a host, for a test that makes no
    /// other: calls that carry it are never skipped for one another.
    pub fn of_a_first_search() -> Self {
        Self {
            generation: SearchGeneration(1),
            sequence: 0,
        }
    }
}
