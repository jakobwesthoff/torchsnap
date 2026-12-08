// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the highlight offsets a gadget computes itself.

use crate::ui;

#[test]
fn highlight_turns_chars_and_byte_ranges_into_utf16_offsets() {
    assert_eq!(ui::highlight::chars("😀ab", &[1, 2]), [2, 3]);
    assert_eq!(ui::highlight::chars("😀ab", &[0]), [0, 1]);
    assert_eq!(ui::highlight::range("😀ab", 4..6), [2, 3]);
    assert_eq!(ui::highlight::range("😀ab", 0..4), [0, 1]);
    // A range that starts inside a char takes the chars that start in it.
    assert_eq!(ui::highlight::range("😀ab", 2..5), [2]);
    assert_eq!(ui::highlight::range("ab", 5..9), Vec::<u32>::new());
}

#[test]
fn highlight_chars_ignores_indices_past_the_end_and_repeats() {
    assert_eq!(ui::highlight::chars("ab", &[1, 1, 7]), [1]);
}
