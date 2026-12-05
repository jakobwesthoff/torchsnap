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
mod tests {
    use super::*;
    #[test]
    fn an_item_is_built_from_its_key_and_score() {
        let item = FrecencyItem::new("a", 9);
        assert_eq!((item.key.as_str(), item.score), ("a", 9));
    }

    #[test]
    fn an_item_converts_both_ways_and_the_host_one_carries_no_props() {
        let wit = crate::torchsnap::host::frecency::FrecencyItem::from(FrecencyItem::new("a", 9));
        assert_eq!((wit.key.as_str(), wit.score), ("a", 9));
        assert!(wit.props.is_empty());
        assert_eq!(FrecencyItem::from(wit), FrecencyItem::new("a", 9));
    }

    #[test]
    fn the_calls_read_the_fakes_by_view() {
        let fakes = crate::testing::fakes();
        fakes.set_frecency(
            true,
            vec![
                FrecencyItem::new("x", 5),
                FrecencyItem::new("view:picker:a", 4),
            ],
        );
        assert!(is_enabled());
        assert_eq!(top_items(None, 10), [FrecencyItem::new("x", 5)]);
        assert_eq!(top_items(Some("picker"), 10), [FrecencyItem::new("a", 4)]);
    }
}
