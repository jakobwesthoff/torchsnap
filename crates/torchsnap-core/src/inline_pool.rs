// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The inline pool
//
// Every gadget of a search may offer one inline view. The launcher shows
// one: the offer with the highest score, a tie going to a bundled gadget
// and then to the lower gadget id. Offers arrive one gadget at a time and
// a gadget's refresh can replace or take back its offer, so the pool keeps
// the latest offer of every gadget and picks the winner when asked.
// =========================================================

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::commands::types::InlineOffer;

/// Offers above this count as this. The validator holds an offer to it
/// already, so the clamp here only guards the ordering.
const MAX_SCORE: u32 = 1_000;

/// The inline offers of the current search, one per gadget. An offer is
/// shared: the winner goes on to the launcher and stays the one shown
/// without its content being copied.
#[derive(Debug, Default)]
pub(crate) struct InlinePool {
    offers: BTreeMap<String, Arc<InlineOffer>>,
}

impl InlinePool {
    /// Set the offer of `gadget`, or take it back with `None`.
    pub(crate) fn offer(&mut self, gadget: &str, offer: Option<InlineOffer>) {
        match offer {
            Some(offer) => {
                self.offers.insert(gadget.to_owned(), Arc::new(offer));
            }
            None => {
                self.offers.remove(gadget);
            }
        }
    }

    /// The offer that wins. `is_bundled` says whether a gadget ships with
    /// the app.
    pub(crate) fn winner(&self, is_bundled: impl Fn(&str) -> bool) -> Option<&Arc<InlineOffer>> {
        // The map is ordered by gadget id, so the first of equal keys is
        // the lower id.
        self.offers
            .iter()
            .min_by_key(|(gadget, offer)| {
                (
                    Reverse(offer.score.min(MAX_SCORE)),
                    !is_bundled(gadget.as_str()),
                )
            })
            .map(|(_, offer)| offer)
    }
}

#[cfg(test)]
#[path = "inline_pool_tests.rs"]
mod tests;
