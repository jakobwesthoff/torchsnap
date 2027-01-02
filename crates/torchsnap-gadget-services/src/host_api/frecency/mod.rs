// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Frecency System
//
// Tracks frequency + recency of user selections to boost
// commonly-used items in search results. Every selection
// records a timestamped event; scores are computed from
// Firefox-style bucketed decay weights.
//
// Architecture:
// - FrecencyStore: central store wrapping SqlStorage, shared
//   via Arc across the gadget host and the app.
// - GadgetFrecency: gadget-scoped wrapper that binds the
//   gadget_id, following the GadgetSettings pattern.
// - FrecencyTarget: trait for types that can receive a score
//   bonus, such as SourcedEntry.
// =========================================================

mod gadget_frecency;
mod schema;
mod store;

pub use gadget_frecency::GadgetFrecency;
pub use store::{FrecencyStats, FrecencyStore};

use torchsnap_gadget_manifest::ItemId;

// =========================================================
// FrecencyTarget — trait for score application
// =========================================================

/// Whether `item_id` is a view's item, stored as `view:<view>:<key>`. The
/// prefix is reserved for them, byte for byte, so a key of the result list
/// never starts with it.
pub fn is_view_item(item_id: &str) -> bool {
    item_id.starts_with("view:")
}

/// Types that can receive a frecency score bonus.
///
/// [`FrecencyStore::apply_scores`] works over whatever the host ranks, such
/// as a `SourcedEntry`.
pub trait FrecencyTarget {
    /// The item ID used to look up the frecency score.
    fn item_id(&self) -> &ItemId;
    /// Add a bonus to this item's search score.
    fn boost_score(&mut self, bonus: u32);
}

// =========================================================
// FrecencyItem — top-N result
// =========================================================

/// A single item with its computed frecency score, returned
/// by `top_items()` for empty-query cases (e.g., emoji picker).
#[derive(Debug, Clone)]
pub struct FrecencyItem {
    pub item_id: ItemId,
    pub score: u32,
}
