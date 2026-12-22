// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::commands::types::EntryActions;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_ui_kit::components::horizontal_divider;

fn offer(owner: &str, key: &str, score: u32) -> InlineOffer {
    InlineOffer {
        owner: gid(owner),
        key: key.to_owned(),
        title: key.to_owned(),
        score,
        actions: EntryActions::new(),
        content: horizontal_divider(),
        icons: Default::default(),
        markdown: Default::default(),
        images: Default::default(),
    }
}

fn winner_of(pool: &InlinePool, bundled: &[&str]) -> Option<String> {
    pool.winner(|id| bundled.contains(&id.as_str()))
        .map(|offer| offer.owner.to_string())
}

#[test]
fn an_empty_pool_has_no_winner() {
    assert_eq!(winner_of(&InlinePool::default(), &[]), None);
}

#[test]
fn the_highest_score_wins() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("a"), Some(offer("a", "k", 400)));
    pool.offer(&gid("b"), Some(offer("b", "k", 900)));
    pool.offer(&gid("c"), Some(offer("c", "k", 500)));
    assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
}

#[test]
fn a_bundled_gadget_wins_a_tie_even_when_its_id_sorts_later() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("aaa"), Some(offer("aaa", "k", 1_000)));
    pool.offer(
        &gid("app-torchsnap-calculator"),
        Some(offer("app-torchsnap-calculator", "k", 1_000)),
    );
    assert_eq!(
        winner_of(&pool, &["app-torchsnap-calculator"]),
        Some("app-torchsnap-calculator".to_owned())
    );
    assert_eq!(winner_of(&pool, &[]), Some("aaa".to_owned()));
}

#[test]
fn a_tie_among_gadgets_of_one_kind_goes_to_the_lower_id() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("zz"), Some(offer("zz", "k", 700)));
    pool.offer(&gid("mm"), Some(offer("mm", "k", 700)));
    assert_eq!(winner_of(&pool, &[]), Some("mm".to_owned()));
    assert_eq!(winner_of(&pool, &["zz", "mm"]), Some("mm".to_owned()));
}

#[test]
fn a_higher_score_beats_a_bundled_gadget() {
    let mut pool = InlinePool::default();
    pool.offer(
        &gid("app-torchsnap-calculator"),
        Some(offer("app-torchsnap-calculator", "k", 500)),
    );
    pool.offer(&gid("other"), Some(offer("other", "k", 501)));
    assert_eq!(
        winner_of(&pool, &["app-torchsnap-calculator"]),
        Some("other".to_owned())
    );
}

#[test]
fn a_later_offer_replaces_the_earlier_one_of_the_same_gadget() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("a"), Some(offer("a", "first", 100)));
    pool.offer(&gid("a"), Some(offer("a", "second", 100)));
    let winner = pool.winner(|_| false).expect("a winner");
    assert_eq!(winner.key, "second");
}

#[test]
fn taking_an_offer_back_lets_the_next_best_win() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("a"), Some(offer("a", "k", 900)));
    pool.offer(&gid("b"), Some(offer("b", "k", 100)));
    pool.offer(&gid("a"), None);
    assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
    pool.offer(&gid("b"), None);
    assert_eq!(winner_of(&pool, &[]), None);
}
