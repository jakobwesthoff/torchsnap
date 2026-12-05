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
mod tests {
    use super::*;
    use crate::commands::types::EntryActions;
    use torchsnap_gadget_ui::model;
    use torchsnap_gadget_ui::ui;

    fn offer(owner: &str, key: &str, score: u32) -> InlineOffer {
        InlineOffer {
            owner: owner.to_owned(),
            key: key.to_owned(),
            title: key.to_owned(),
            score,
            actions: EntryActions::new(),
            content: model::Content::from(ui::divider())
                .validate()
                .expect("a divider is valid")
                .value
                .map_icons(&mut |_| None),
            markdown: Default::default(),
            images: Default::default(),
        }
    }

    fn winner_of(pool: &InlinePool, bundled: &[&str]) -> Option<String> {
        pool.winner(|id| bundled.contains(&id))
            .map(|offer| offer.owner.clone())
    }

    #[test]
    fn an_empty_pool_has_no_winner() {
        assert_eq!(winner_of(&InlinePool::default(), &[]), None);
    }

    #[test]
    fn the_highest_score_wins() {
        let mut pool = InlinePool::default();
        pool.offer("a", Some(offer("a", "k", 400)));
        pool.offer("b", Some(offer("b", "k", 900)));
        pool.offer("c", Some(offer("c", "k", 500)));
        assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
    }

    #[test]
    fn a_score_over_1000_counts_as_1000_and_ties_1000() {
        let mut pool = InlinePool::default();
        pool.offer("b", Some(offer("b", "k", 1_000)));
        pool.offer("a", Some(offer("a", "k", 1_500)));
        // Equal after the clamp: the lower id wins, not the larger number.
        assert_eq!(winner_of(&pool, &[]), Some("a".to_owned()));
        pool.offer("a", Some(offer("a", "k", 999)));
        assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
    }

    #[test]
    fn a_bundled_gadget_wins_a_tie_even_when_its_id_sorts_later() {
        let mut pool = InlinePool::default();
        pool.offer("aaa", Some(offer("aaa", "k", 1_000)));
        pool.offer("calculator", Some(offer("calculator", "k", 1_000)));
        assert_eq!(
            winner_of(&pool, &["calculator"]),
            Some("calculator".to_owned())
        );
        assert_eq!(winner_of(&pool, &[]), Some("aaa".to_owned()));
    }

    #[test]
    fn a_tie_among_gadgets_of_one_kind_goes_to_the_lower_id() {
        let mut pool = InlinePool::default();
        pool.offer("zz", Some(offer("zz", "k", 700)));
        pool.offer("mm", Some(offer("mm", "k", 700)));
        assert_eq!(winner_of(&pool, &[]), Some("mm".to_owned()));
        assert_eq!(winner_of(&pool, &["zz", "mm"]), Some("mm".to_owned()));
    }

    #[test]
    fn a_higher_score_beats_a_bundled_gadget() {
        let mut pool = InlinePool::default();
        pool.offer("calculator", Some(offer("calculator", "k", 500)));
        pool.offer("other", Some(offer("other", "k", 501)));
        assert_eq!(winner_of(&pool, &["calculator"]), Some("other".to_owned()));
    }

    #[test]
    fn a_later_offer_replaces_the_earlier_one_of_the_same_gadget() {
        let mut pool = InlinePool::default();
        pool.offer("a", Some(offer("a", "first", 100)));
        pool.offer("a", Some(offer("a", "second", 100)));
        let winner = pool.winner(|_| false).expect("a winner");
        assert_eq!(winner.key, "second");
    }

    #[test]
    fn taking_an_offer_back_lets_the_next_best_win() {
        let mut pool = InlinePool::default();
        pool.offer("a", Some(offer("a", "k", 900)));
        pool.offer("b", Some(offer("b", "k", 100)));
        pool.offer("a", None);
        assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
        pool.offer("b", None);
        assert_eq!(winner_of(&pool, &[]), None);
    }
}
