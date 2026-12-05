// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn every_interaction_takes_the_next_number() {
    let counter = InteractionCounter::default();
    assert_eq!(counter.current(), 0);

    let first = counter.bump();
    let second = counter.bump();

    assert_eq!((first.value, second.value), (1, 2));
    assert_eq!(counter.current(), 2);
}

#[test]
fn a_clone_counts_with_the_original() {
    let counter = InteractionCounter::default();
    let shared = counter.clone();

    counter.bump();

    assert_eq!(shared.current(), 1);
}
