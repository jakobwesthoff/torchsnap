// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget's own usage history, for the empty-query cases that show the
//! most used items.

use crate::torchsnap::host::frecency as wit;

/// An item with its frecency score. The score is a relative ordering key,
/// not a magnitude.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrecencyItem {
    /// The key the gadget's tree gave the item.
    pub key: String,
    /// The score; the best come first.
    pub score: u32,
}

impl FrecencyItem {
    /// An item with `key` and `score`.
    pub fn new(key: impl Into<String>, score: u32) -> Self {
        Self {
            key: key.into(),
            score,
        }
    }
}

impl From<wit::FrecencyItem> for FrecencyItem {
    fn from(item: wit::FrecencyItem) -> Self {
        Self {
            key: item.key,
            score: item.score,
        }
    }
}

impl From<FrecencyItem> for wit::FrecencyItem {
    fn from(item: FrecencyItem) -> Self {
        Self {
            key: item.key,
            score: item.score,
            props: Vec::new(),
        }
    }
}

/// Whether the host keeps a usage history at all. When it does not,
/// [`top_items`] is empty and a gadget falls back to a static order.
pub fn is_enabled() -> bool {
    crate::imports::frecency::is_enabled()
}

/// The `limit` best items, highest score first. `None` reads the items of
/// the result list, `Some(name)` those of the view of the gadget with that
/// name, each by the key the tree gave it.
pub fn top_items(view: Option<&str>, limit: u32) -> Vec<FrecencyItem> {
    crate::imports::frecency::top_items(view, limit)
        .into_iter()
        .map(Into::into)
        .collect()
}

#[cfg(test)]
#[path = "frecency_tests.rs"]
mod tests;
