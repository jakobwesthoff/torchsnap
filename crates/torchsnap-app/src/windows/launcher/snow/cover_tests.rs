// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn each_opening_adds_a_piece_until_the_cover_is_full() {
    let mut cover = SnowCover::after(None);
    let mut growth = cover.growth();
    for _ in 1..FULL {
        assert!(!cover.is_full());
        cover = SnowCover::after(Some(cover));
        assert!(cover.growth() > growth);
        growth = cover.growth();
    }
    assert!(cover.is_full());
    assert_eq!(growth, 1.0);
    assert_eq!(cover.with_another_piece(), None);
}

#[test]
fn the_opening_after_a_full_cover_starts_anew() {
    let full = SnowCover { pieces: FULL };
    assert_eq!(SnowCover::after(Some(full)), SnowCover::after(None));
}
