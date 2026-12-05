// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
