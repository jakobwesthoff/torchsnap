// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::highlights;

#[test]
fn a_highlight_ignores_case() {
    assert_eq!(
        highlights("Werwolf", "werwolf"),
        (0..7).collect::<Vec<u32>>()
    );
}

#[test]
fn a_highlight_matches_an_umlaut_with_its_plain_vowel() {
    assert_eq!(
        highlights("Werwölfe", "werwolf"),
        (0..7).collect::<Vec<u32>>()
    );
}

#[test]
fn a_highlight_starts_where_the_word_stands_inside_the_title() {
    assert_eq!(
        highlights("Ambras-Syndrom; Werwolf-Syndrom", "werwolf"),
        (16..23).collect::<Vec<u32>>()
    );
}

#[test]
fn a_title_without_the_word_has_no_highlight() {
    assert!(highlights("wolfman", "werwolf").is_empty());
}
