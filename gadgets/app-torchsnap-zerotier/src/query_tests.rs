// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn live_row(id: &str, name: &str, state: NetworkState) -> NetworkRow {
    NetworkRow {
        id: id.into(),
        name: name.into(),
        state,
        assigned_addresses: vec![],
    }
}

// ---- intent_for -----------------------------------------

#[test]
fn empty_query_returns_none_intent() {
    assert_eq!(intent_for(""), Intent::None);
    assert_eq!(intent_for("   "), Intent::None);
}

#[test]
fn bare_16_hex_chars_returns_join_by_id() {
    let intent = intent_for("AbCdEf0123456789");
    assert_eq!(intent, Intent::JoinById("abcdef0123456789".into()));
}

#[test]
fn fifteen_hex_chars_falls_back_to_match() {
    // One char short — not a valid ZT network id.
    let intent = intent_for("abcdef012345678");
    assert_eq!(intent, Intent::Match("abcdef012345678".into()));
}

#[test]
fn seventeen_hex_chars_falls_back_to_match() {
    let intent = intent_for("abcdef01234567890");
    assert_eq!(intent, Intent::Match("abcdef01234567890".into()));
}

#[test]
fn non_hex_chars_fall_back_to_match() {
    let intent = intent_for("homenet");
    assert_eq!(intent, Intent::Match("homenet".into()));
}

#[test]
fn whitespace_is_trimmed_before_intent_detection() {
    let intent = intent_for("  abcdef0123456789  ");
    assert_eq!(intent, Intent::JoinById("abcdef0123456789".into()));
}

// ---- entry_id -------------------------------------------

#[test]
fn entry_id_is_lowercase_prefixed() {
    assert_eq!(entry_id("ABCDEF0123456789"), "network:abcdef0123456789");
}

// ---- match_networks -------------------------------------

#[test]
fn match_returns_empty_when_no_rows_match() {
    let rows = vec![live_row(
        "1111111111111111",
        "homenet",
        NetworkState::Connected,
    )];
    let matches = match_networks("zzz-no-overlap-zzz", &rows);
    assert!(matches.is_empty());
}

#[test]
fn connected_ranks_above_joined_offline_for_same_query() {
    let rows = vec![
        live_row(
            "1111111111111111",
            "homenet",
            NetworkState::JoinedOffline(NetworkStatus::RequestingConfiguration),
        ),
        live_row("2222222222222222", "homenet", NetworkState::Connected),
    ];
    let matches = match_networks("homenet", &rows);
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].row.id, "2222222222222222"); // Connected first
    assert!(matches[0].score > matches[1].score);
}

#[test]
fn joined_offline_ranks_above_known_only() {
    let rows = vec![
        live_row("1111111111111111", "homenet", NetworkState::KnownOnly),
        live_row(
            "2222222222222222",
            "homenet",
            NetworkState::JoinedOffline(NetworkStatus::AccessDenied),
        ),
    ];
    let matches = match_networks("homenet", &rows);
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].row.id, "2222222222222222");
}

#[test]
fn partial_id_query_does_not_match_when_name_does_not_match() {
    let rows = vec![live_row(
        "abcdef0123456789",
        "homenet",
        NetworkState::Connected,
    )];
    // Query is a prefix of the id but doesn't appear in the
    // name. Partial-id matching is intentionally not
    // supported — full-id queries take the `JoinById` path.
    let matches = match_networks("abcdef", &rows);
    assert!(matches.is_empty());
}

#[test]
fn name_match_carries_highlight_positions() {
    let rows = vec![live_row(
        "1111111111111111",
        "homenet",
        NetworkState::Connected,
    )];
    let matches = match_networks("hom", &rows);
    assert_eq!(matches.len(), 1);
    assert_eq!(
        matches[0].title_highlight_positions,
        vec![0, 1, 2],
        "expected highlight on the prefix",
    );
}

#[test]
fn a_name_match_is_highlighted_in_utf16_units() {
    // The house emoji takes 2 UTF-16 units, the space 1.
    let rows = vec![live_row(
        "1111111111111111",
        "🏠 home",
        NetworkState::Connected,
    )];
    let matches = match_networks("home", &rows);
    assert_eq!(matches[0].title_highlight_positions, vec![3, 4, 5, 6]);
}

#[test]
fn a_name_is_lit_as_the_launcher_draws_it_cleaned() {
    // The bidi control is not drawn, so the lit letters start at 0.
    let rows = vec![live_row(
        "1111111111111111",
        "\u{202e}home",
        NetworkState::Connected,
    )];
    let matches = match_networks("home", &rows);
    assert_eq!(matches[0].title_highlight_positions, vec![0, 1, 2, 3]);
}

#[test]
fn a_query_of_only_matcher_syntax_keeps_every_network_unlit_by_its_state() {
    let rows = vec![
        live_row("1111111111111111", "office", NetworkState::KnownOnly),
        live_row("2222222222222222", "homenet", NetworkState::Connected),
    ];
    let matches = match_networks("^", &rows);
    let found: Vec<(&str, u32)> = matches
        .iter()
        .map(|m| (m.row.id.as_str(), m.score))
        .collect();
    assert_eq!(
        found,
        [
            ("2222222222222222", base_score_for(NetworkState::Connected)),
            ("1111111111111111", base_score_for(NetworkState::KnownOnly)),
        ]
    );
    assert!(
        matches
            .iter()
            .all(|m| m.title_highlight_positions.is_empty())
    );
}

#[test]
fn case_insensitive_name_match() {
    let rows = vec![live_row(
        "1111111111111111",
        "HomeNet",
        NetworkState::Connected,
    )];
    let matches = match_networks("homenet", &rows);
    assert_eq!(matches.len(), 1);
}

// ---- base_score tiers -----------------------------------

#[test]
fn base_scores_form_strict_descending_tiers() {
    let connected = base_score_for(NetworkState::Connected);
    let joined = base_score_for(NetworkState::JoinedOffline(NetworkStatus::Ok));
    let known = base_score_for(NetworkState::KnownOnly);
    assert!(connected > joined && joined > known);
    assert!(known > SYNTHETIC_CONNECT_SCORE);
}

// ---- addresses_zerotier ---------------------------------

#[test]
fn empty_intent_does_not_address_zerotier() {
    assert!(!addresses_zerotier(&Intent::None, &[]));
}

#[test]
fn network_id_addresses_zerotier() {
    let intent = intent_for("abcdef0123456789");
    assert!(addresses_zerotier(&intent, &[]));
}

#[test]
fn keyword_prefix_addresses_zerotier() {
    for query in ["zer", "Zero", "zerotier", "zerotier lab"] {
        assert!(addresses_zerotier(&intent_for(query), &[]), "{query}");
    }
}

#[test]
fn short_or_foreign_first_word_does_not_address_zerotier() {
    for query in ["ze", "zeroth", "lab zerotier", "firefox"] {
        assert!(!addresses_zerotier(&intent_for(query), &[]), "{query}");
    }
}

#[test]
fn remembered_network_name_addresses_zerotier() {
    let known = [live_row(
        "aaaa000000000001",
        "starling-lab",
        NetworkState::KnownOnly,
    )];
    assert!(addresses_zerotier(&intent_for("starling"), &known));
    assert!(!addresses_zerotier(&intent_for("firefox"), &known));
}
