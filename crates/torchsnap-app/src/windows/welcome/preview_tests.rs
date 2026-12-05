// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_matches_point_at_the_letters_of_the_query() {
    for result in &RESULTS {
        let units: Vec<u16> = result.title.encode_utf16().collect();
        let matched: String = result
            .matches
            .iter()
            .map(|&at| String::from_utf16_lossy(&units[at as usize..=at as usize]).to_lowercase())
            .collect();
        assert_eq!(matched, QUERY, "{}", result.title);
    }
}

#[test]
fn every_result_icon_is_a_heroicon_of_the_set() {
    for result in &RESULTS {
        let path = torchsnap_ui::assets::hero_icon_path(
            &torchsnap_ui::assets::HeroIconAssets,
            result.icon,
        );
        assert_eq!(path.as_ref(), format!("heroicons/{}.svg", result.icon));
    }
}

#[test]
fn the_mascot_stands_on_the_card() {
    let placement = mascot_placement();
    assert_eq!(placement.left + placement.size / 2.0, CARD_WIDTH / 2.0);
    assert_eq!(placement.top + placement.size, FEET_DEPTH);
}
