// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One search, from the query to `Done`, and what stays of it on screen.

mod entry_store;
mod inline_view;
mod refresh;

pub(crate) use entry_store::{EntryStore, InlineUnresolved, Unresolved};
pub(crate) use inline_view::InlinePool;
#[cfg(test)]
pub(crate) use refresh::REFRESH_WINDOW;
pub(crate) use refresh::{RefreshHub, Searched};
