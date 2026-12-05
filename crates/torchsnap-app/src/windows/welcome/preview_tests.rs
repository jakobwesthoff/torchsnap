// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_matches_point_at_the_letters_of_the_query() {
    for result in &RESULTS {
        let chars: Vec<char> = result.title.chars().collect();
        let matched: String = result
            .matches
            .iter()
            .map(|&at| chars[at].to_ascii_lowercase())
            .collect();
        assert_eq!(matched, QUERY, "{}", result.title);
    }
}

#[test]
fn the_mascot_stands_on_the_card() {
    let placement = mascot_placement();
    assert_eq!(placement.left + placement.size / 2.0, CARD_WIDTH / 2.0);
    assert_eq!(placement.top + placement.size, FEET_DEPTH);
}
