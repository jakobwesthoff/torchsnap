// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// The byte ranges as `(start, end)` pairs.
fn ranges(text: &str, positions: &[usize]) -> Vec<(usize, usize)> {
    highlight_ranges(text, positions, HighlightStyle::default())
        .into_iter()
        .map(|(range, _)| (range.start, range.end))
        .collect()
}

#[test]
fn adjacent_positions_merge_into_one_range() {
    assert_eq!(ranges("Safari", &[0, 1, 2]), [(0, 3)]);
    assert_eq!(ranges("Safari", &[0, 2]), [(0, 1), (2, 3)]);
}

#[test]
fn positions_are_chars_and_ranges_are_bytes() {
    // `ü` and `ß` take two bytes each.
    assert_eq!(ranges("Grüße", &[2, 3]), [(2, 6)]);
    assert_eq!(ranges("Grüße", &[4]), [(6, 7)]);
}

#[test]
fn unsorted_duplicate_and_out_of_range_positions_are_tolerated() {
    assert_eq!(ranges("Safari", &[3, 1, 1, 2, 40]), [(1, 4)]);
    assert!(ranges("", &[0]).is_empty());
}
