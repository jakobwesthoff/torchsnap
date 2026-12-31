// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Both MATCH strings of `query`: the fragments index's, then the words
/// index's.
fn assert_terms(query: &str, fragments: Option<&str>, words: Option<&str>) {
    let expected = MatchTerms {
        fragments: fragments.map(str::to_owned),
        words: words.map(str::to_owned),
    };
    assert_eq!(match_terms(query), expected, "{query:?}");
}

// ----- splitting --------------------------------------------------------

#[test]
fn single_word_is_quoted() {
    assert_terms("resume", Some(r#""resume""#), None);
}

#[test]
fn words_are_anded() {
    assert_terms("hello world", Some(r#""hello" "world""#), None);
}

#[test]
fn runs_of_separators_collapse() {
    assert_terms("a   ---   b", None, Some(r#""a"* "b"*"#));
}

#[test]
fn leading_and_trailing_separators_are_dropped() {
    assert_terms("  --resume  ", Some(r#""resume""#), None);
}

#[test]
fn hyphenated_flag_becomes_plain_tokens() {
    assert_terms("claude --resume", Some(r#""claude" "resume""#), None);
}

#[test]
fn partially_typed_flag_drops_the_dangling_separator() {
    assert_terms("claude -", Some(r#""claude""#), None);
}

#[test]
fn domain_splits_on_the_dot() {
    assert_terms("example.com", Some(r#""example" "com""#), None);
}

#[test]
fn url_path_splits_on_slashes_and_colon() {
    assert_terms(
        "https://example.com/foo/bar",
        Some(r#""https" "example" "com" "foo" "bar""#),
        None,
    );
}

#[test]
fn uuid_fragment_splits_on_hyphens() {
    assert_terms("979713a6-1365", Some(r#""979713a6" "1365""#), None);
}

#[test]
fn code_punctuation_is_stripped() {
    assert_terms(
        "fn main() { let x = 1; }",
        Some(r#""main" "let""#),
        Some(r#""fn"* "x"* "1"*"#),
    );
}

#[test]
fn unbalanced_quote_is_stripped() {
    assert_terms(r#""quoted"#, Some(r#""quoted""#), None);
}

#[test]
fn embedded_quotes_are_stripped_as_separators() {
    assert_terms(r#"say "hi" now"#, Some(r#""say" "now""#), Some(r#""hi"*"#));
}

#[test]
fn column_filter_syntax_is_neutralized() {
    // Bare `display_text:foo` would be an FTS5 column filter.
    assert_terms("display_text:foo", Some(r#""display" "text" "foo""#), None);
}

// ----- FTS5 keywords ----------------------------------------------------

#[test]
fn keywords_are_quoted_into_literal_terms() {
    assert_terms("AND", Some(r#""AND""#), None);
    assert_terms("OR", None, Some(r#""OR"*"#));
    assert_terms("NOT", Some(r#""NOT""#), None);
    assert_terms("NEAR", Some(r#""NEAR""#), None);
}

// ----- empty and separator-only input -----------------------------------

#[test]
fn empty_input_has_no_query() {
    assert_terms("", None, None);
}

#[test]
fn whitespace_only_input_has_no_query() {
    assert_terms("   \t\n ", None, None);
}

#[test]
fn separator_only_input_has_no_query() {
    assert_terms("---", None, None);
    assert_terms("://", None, None);
    assert_terms(r#""""#, None, None);
}

// ----- which index ------------------------------------------------------

#[test]
fn a_term_goes_to_the_fragments_from_three_characters_on() {
    assert_terms("ab", None, Some(r#""ab"*"#));
    assert_terms("abc", Some(r#""abc""#), None);
}

#[test]
fn the_length_of_a_term_counts_characters_and_not_bytes() {
    assert_terms("äö", None, Some(r#""äö"*"#));
}

// ----- Unicode ----------------------------------------------------------

#[test]
fn accents_as_marks_of_their_own_are_left_out_and_count_for_nothing() {
    assert_terms("Cafe\u{301}s", Some(r#""Cafes""#), None);
    assert_terms("e\u{301}t", None, Some(r#""et"*"#));
}

#[test]
fn diacritics_are_kept_in_the_token() {
    // Both indexes fold diacritics themselves, so the term is passed on
    // as typed.
    assert_terms("München", Some(r#""München""#), None);
}

#[test]
fn cjk_runs_stay_a_single_token() {
    assert_terms("日本語", Some(r#""日本語""#), None);
}

#[test]
fn emoji_are_separators() {
    assert_terms("hello 👋 world", Some(r#""hello" "world""#), None);
}
