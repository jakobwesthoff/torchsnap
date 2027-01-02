// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One search, from the query to `Done`, and what stays of it on screen.

mod catalogs;
mod current_search;
mod entry_store;
mod inline_view;
pub(crate) mod prefixes;
mod refresh;
mod run;

pub(crate) use current_search::CurrentSearch;
pub(crate) use entry_store::Unresolved;
pub(crate) use inline_view::InlineUnresolved;
pub use prefixes::Route;
#[cfg(test)]
pub(crate) use refresh::REFRESH_WINDOW;
pub(crate) use refresh::RefreshHub;
pub use run::BegunSearch;

/// How the rows of one gadget's answer are sorted.
#[derive(Clone, Copy)]
enum RowOrder {
    /// One gadget answers behind its prefix: by score alone and stably, so
    /// its own order holds among equal scores.
    OfTheGadget,
    /// The rows go into one list with other gadgets' rows.
    Merged,
}
