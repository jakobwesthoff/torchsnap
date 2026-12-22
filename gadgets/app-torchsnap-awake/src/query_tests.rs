// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Shorthand for asserting a valid start request.
fn start(minutes: Option<u32>, display: bool) -> Query {
    Query::Start(StartRequest {
        minutes,
        display_sleep_allowed: display,
    })
}

// ---- keyword recognition --------------------------------

#[test]
fn keyword_prefixes_of_awake_match_from_length_three() {
    assert_eq!(parse("awa"), Query::Status);
    assert_eq!(parse("awak"), Query::Status);
    assert_eq!(parse("awake"), Query::Status);
}

#[test]
fn keyword_prefixes_of_amphetamine_match_from_length_three() {
    assert_eq!(parse("amp"), Query::Status);
    assert_eq!(parse("amphet"), Query::Status);
    assert_eq!(parse("amphetamine"), Query::Status);
}

#[test]
fn too_short_keyword_prefixes_do_not_match() {
    assert_eq!(parse("aw"), Query::NoMatch);
    assert_eq!(parse("a"), Query::NoMatch);
    assert_eq!(parse("am"), Query::NoMatch);
}

#[test]
fn overshoot_tokens_are_not_prefixes_and_do_not_match() {
    // Longer than the keyword: the keyword is not a prefix of
    // the token, and the token is not a prefix of the keyword.
    assert_eq!(parse("awakening"), Query::NoMatch);
    assert_eq!(parse("awoke"), Query::NoMatch);
    assert_eq!(parse("amphetamines"), Query::NoMatch);
}

#[test]
fn keyword_as_substring_of_first_token_does_not_match() {
    assert_eq!(parse("myawake"), Query::NoMatch);
    assert_eq!(parse("awakeish"), Query::NoMatch);
    assert_eq!(parse("stayawake"), Query::NoMatch);
}

#[test]
fn keyword_matching_is_case_insensitive() {
    assert_eq!(parse("AWAKE"), Query::Status);
    assert_eq!(parse("Awake"), Query::Status);
    assert_eq!(parse("AmP"), Query::Status);
}

#[test]
fn empty_and_whitespace_only_queries_do_not_match() {
    assert_eq!(parse(""), Query::NoMatch);
    assert_eq!(parse("   "), Query::NoMatch);
    assert_eq!(parse("\t \n"), Query::NoMatch);
}

// ---- bare keyword ---------------------------------------

#[test]
fn bare_keyword_with_surrounding_whitespace_is_status() {
    assert_eq!(parse("  awake  "), Query::Status);
}

// ---- compact durations ----------------------------------

#[test]
fn compact_minutes_duration() {
    assert_eq!(parse("awake 30m"), start(Some(30), false));
}

#[test]
fn compact_hours_duration_converts_to_minutes() {
    assert_eq!(parse("awake 2h"), start(Some(120), false));
}

#[test]
fn compact_combined_duration_sums_hours_and_minutes() {
    assert_eq!(parse("awake 1h30m"), start(Some(90), false));
}

#[test]
fn compact_combined_duration_with_larger_values() {
    assert_eq!(parse("awake 3h45m"), start(Some(225), false));
}

// ---- two-token durations --------------------------------

#[test]
fn number_with_minute_unit_words() {
    assert_eq!(parse("awake 45 m"), start(Some(45), false));
    assert_eq!(parse("awake 45 min"), start(Some(45), false));
    assert_eq!(parse("awake 45 mins"), start(Some(45), false));
    assert_eq!(parse("awake 45 minute"), start(Some(45), false));
    assert_eq!(parse("awake 45 minutes"), start(Some(45), false));
}

#[test]
fn number_with_hour_unit_words_converts_to_minutes() {
    assert_eq!(parse("awake 2 h"), start(Some(120), false));
    assert_eq!(parse("awake 2 hr"), start(Some(120), false));
    assert_eq!(parse("awake 2 hrs"), start(Some(120), false));
    assert_eq!(parse("awake 2 hour"), start(Some(120), false));
    assert_eq!(parse("awake 2 hours"), start(Some(120), false));
}

// ---- display flag ---------------------------------------

#[test]
fn display_flag_alone_is_indefinite_session() {
    assert_eq!(parse("awake display"), start(None, true));
}

#[test]
fn display_flag_before_duration() {
    assert_eq!(parse("awake display 30m"), start(Some(30), true));
}

#[test]
fn display_flag_after_duration() {
    assert_eq!(parse("awake 30m display"), start(Some(30), true));
}

#[test]
fn display_flag_with_two_token_duration_in_either_order() {
    assert_eq!(parse("awake 2 hours display"), start(Some(120), true));
    assert_eq!(parse("awake display 2 hours"), start(Some(120), true));
}

// ---- zero durations -------------------------------------

#[test]
fn zero_compact_minutes_is_invalid() {
    assert_eq!(parse("awake 0m"), Query::Hint);
}

#[test]
fn zero_compact_hours_is_invalid() {
    assert_eq!(parse("awake 0h"), Query::Hint);
}

#[test]
fn zero_compact_combined_is_invalid() {
    assert_eq!(parse("awake 0h0m"), Query::Hint);
}

#[test]
fn zero_two_token_duration_is_invalid() {
    assert_eq!(parse("awake 0 min"), Query::Hint);
    assert_eq!(parse("awake 0 hours"), Query::Hint);
}

// ---- overflow -------------------------------------------

#[test]
fn compact_minutes_beyond_u32_is_invalid() {
    // 4294967296 == u32::MAX + 1.
    assert_eq!(parse("awake 4294967296m"), Query::Hint);
}

#[test]
fn compact_hours_overflowing_conversion_is_invalid() {
    assert_eq!(parse("awake 99999999999h"), Query::Hint);
}

#[test]
fn two_token_hours_overflowing_conversion_is_invalid() {
    // Parses as u32 but overflows when multiplied by 60.
    assert_eq!(parse("awake 999999999 hours"), Query::Hint);
}

// ---- duplicate arguments --------------------------------

#[test]
fn duplicate_compact_duration_is_invalid() {
    assert_eq!(parse("awake 30m 2h"), Query::Hint);
}

#[test]
fn duplicate_two_token_duration_is_invalid() {
    assert_eq!(parse("awake 30 min 2 hours"), Query::Hint);
}

#[test]
fn mixed_duplicate_duration_forms_are_invalid() {
    assert_eq!(parse("awake 30m 2 hours"), Query::Hint);
}

#[test]
fn duplicate_display_flag_is_invalid() {
    assert_eq!(parse("awake display display"), Query::Hint);
}

// ---- malformed argument lists ---------------------------

#[test]
fn number_without_unit_is_invalid() {
    assert_eq!(parse("awake 3"), Query::Hint);
}

#[test]
fn number_followed_by_non_unit_token_is_invalid() {
    assert_eq!(parse("awake 3 display"), Query::Hint);
    assert_eq!(parse("awake 3 xyz"), Query::Hint);
}

#[test]
fn unit_word_without_number_is_invalid() {
    assert_eq!(parse("awake min"), Query::Hint);
    assert_eq!(parse("awake h"), Query::Hint);
}

#[test]
fn unrecognized_token_is_invalid() {
    assert_eq!(parse("awake xyz"), Query::Hint);
}

#[test]
fn malformed_compact_token_is_invalid() {
    assert_eq!(parse("awake 1h30"), Query::Hint);
    assert_eq!(parse("awake 30mm"), Query::Hint);
    assert_eq!(parse("awake h30m"), Query::Hint);
    assert_eq!(parse("awake 1m30m"), Query::Hint);
}

#[test]
fn signed_numeric_tokens_are_invalid() {
    // A leading sign is not accepted for durations.
    assert_eq!(parse("awake +5m"), Query::Hint);
    assert_eq!(parse("awake +5 min"), Query::Hint);
}

// ---- whitespace handling --------------------------------

#[test]
fn extra_whitespace_between_tokens_is_ignored() {
    assert_eq!(parse("awake   30m"), start(Some(30), false));
    assert_eq!(
        parse("  awake   45   min   display  "),
        start(Some(45), true)
    );
    assert_eq!(parse("awake\t2\thours"), start(Some(120), false));
}

// ---- hint never regresses to no-match -------------------

#[test]
fn matched_keyword_with_bad_args_never_returns_no_match() {
    // Every invalid-argument case stays on the keyword-matched
    // side of the fence.
    for query in ["awake 3", "awake xyz", "awake 30m 2h", "awake min"] {
        assert_eq!(parse(query), Query::Hint, "query: {query}");
    }
}
