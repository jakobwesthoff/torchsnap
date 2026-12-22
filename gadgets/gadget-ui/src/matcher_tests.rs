// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the matcher a gadget searches its own items with.

use nucleo_matcher::Utf32Str;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};

use crate::ui::{self, Hit, Matcher};

/// The score `nucleo-matcher` gives `text` for `query` in the matcher's
/// configuration, read straight from the crate.
fn catalog_score(query: &str, text: &str) -> Option<u32> {
    let mut config = nucleo_matcher::Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = nucleo_matcher::Matcher::new(config);
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    pattern.score(Utf32Str::new(text, &mut Vec::new()), &mut matcher)
}

/// The indices of `hits`, best first.
fn indices(hits: &[Hit]) -> Vec<usize> {
    hits.iter().map(|hit| hit.index).collect()
}

// --- scoring ---------------------------------------------------------------------

#[test]
fn a_matching_text_scores_on_the_scale_of_the_host_s_catalog() {
    let matcher = Matcher::new("app");
    let expected = catalog_score("app", "Apple").expect("a match");
    assert_eq!(matcher.score(&["Apple"]), Some(expected));
}

#[test]
fn a_text_that_does_not_hold_the_query_scores_nothing() {
    let matcher = Matcher::new("xyz");
    assert_eq!(matcher.score(&["Apple", "Banana"]), None);
}

#[test]
fn the_best_text_on_its_own_wins() {
    let matcher = Matcher::new("app");
    let inner = catalog_score("app", "Pineapple").expect("a match");
    let prefix = catalog_score("app", "Apple").expect("a match");
    assert!(prefix > inner, "a prefix match scores higher");

    // A later text that wins gives its score less one, see below.
    assert_eq!(matcher.score(&["Pineapple", "Apple"]), Some(prefix - 1));
    assert_eq!(matcher.score(&["Apple", "Pineapple"]), Some(prefix));
}

#[test]
fn the_first_text_wins_a_tie_with_a_later_one_by_one_point() {
    // A title and a keyword that match alike: the title ranks first, also
    // against another item whose keyword is that word.
    let matcher = Matcher::new("files");
    let full = catalog_score("files", "Files").expect("a match");
    assert_eq!(matcher.score(&["Files", "Files"]), Some(full));
    assert_eq!(matcher.score(&["Files", "Dateien"]), Some(full));
    assert_eq!(matcher.score(&["Dateien", "Files"]), Some(full - 1));
    assert_eq!(
        matcher.score(&["Dateien", "Ordner", "Files"]),
        Some(full - 1)
    );
}

#[test]
fn a_later_text_that_scores_0_stays_at_0() {
    // A query of only a negative word scores every text it keeps 0.
    let matcher = Matcher::new("!pine");
    assert_eq!(matcher.score(&["Pineapple", "Apple"]), Some(0));
}

#[test]
fn words_spread_over_the_texts_match_the_texts_joined() {
    let matcher = Matcher::new("note groc");
    assert_eq!(matcher.score(&["Note"]), None);
    assert_eq!(matcher.score(&["groceries"]), None);

    let joined = catalog_score("note groc", "Note groceries").expect("a match");
    assert_eq!(matcher.score(&["Note", "groceries"]), Some(joined));
}

#[test]
fn the_joined_texts_count_only_when_no_text_matches_on_its_own() {
    // `apple` alone gets the prefix bonus; inside the joined text
    // `Fruit apple` it would not, so the text alone is what scores.
    let matcher = Matcher::new("apple");
    let alone = catalog_score("apple", "apple").expect("a match");
    let joined = catalog_score("apple", "Fruit apple").expect("a match");
    assert!(alone - 1 > joined);
    assert_eq!(matcher.score(&["Fruit", "apple"]), Some(alone - 1));
}

#[test]
fn the_texts_may_be_any_kind_of_string() {
    let matcher = Matcher::new("app");
    let owned = vec!["Apple".to_owned()];
    let lines = [ui::Line::sanitized("Apple")];
    let expected = matcher.score(&["Apple"]);
    assert!(expected.is_some());
    assert_eq!(matcher.score(&owned), expected);
    assert_eq!(matcher.score(&lines), expected);
    assert_eq!(matcher.score(&[&lines[0]]), expected);
}

#[test]
fn no_texts_match_no_query_but_a_blank_one() {
    let none: [&str; 0] = [];
    assert_eq!(Matcher::new("a").score(&none), None);
    assert_eq!(Matcher::new("").score(&none), Some(0));
}

#[test]
fn the_raw_text_is_scored_as_given() {
    // A line is cut at 256 graphemes. `score` reads the text the caller
    // hands it, whole, and `highlights` the line that is drawn.
    let matcher = Matcher::new("app");
    let long = format!("{} app", "x".repeat(300));
    assert!(matcher.score(&[&long]).is_some());
    assert_eq!(matcher.score(&[ui::Line::sanitized(&long)]), None);
}

// --- blank queries ---------------------------------------------------------------

#[test]
fn a_query_without_words_is_blank_and_keeps_every_text_at_0() {
    // A lone `^` or `!` is matcher syntax without a word to match.
    for query in ["", "   ", "^", "!", " ^ ! "] {
        let matcher = Matcher::new(query);
        assert!(matcher.is_blank(), "{query:?}");
        assert_eq!(matcher.score(&["Apple"]), Some(0), "{query:?}");
        assert_eq!(matcher.score(&["zzz", "qqq"]), Some(0), "{query:?}");
        assert!(matcher.highlights("Apple").is_empty(), "{query:?}");
    }
}

#[test]
fn a_query_with_a_word_is_not_blank() {
    for query in ["a", " a ", "^a", "!a", "a$"] {
        assert!(!Matcher::new(query).is_blank(), "{query:?}");
    }
}

// --- negative words --------------------------------------------------------------

#[test]
fn a_negative_word_drops_a_text_that_holds_it() {
    let matcher = Matcher::new("app !pine");
    assert_eq!(matcher.score(&["Pineapple"]), None);
    assert_eq!(
        matcher.score(&["Apple"]),
        catalog_score("app !pine", "Apple")
    );
}

#[test]
fn a_query_of_only_a_negative_word_keeps_every_other_text_at_0() {
    let matcher = Matcher::new("!pine");
    assert!(!matcher.is_blank());
    assert_eq!(matcher.score(&["Apple"]), Some(0));
    assert_eq!(matcher.score(&["Pineapple"]), None);
    assert!(matcher.highlights("Apple").is_empty());
}

#[test]
fn a_negative_word_judges_each_text_on_its_own() {
    // `Apple` alone holds `app` and not `pine`, so the item is kept
    // although another of its texts holds the negative word.
    let matcher = Matcher::new("app !pine");
    assert_eq!(
        matcher.score(&["Apple", "pine"]),
        catalog_score("app !pine", "Apple")
    );
}

// --- ranking ---------------------------------------------------------------------

#[test]
fn rank_keeps_the_matching_items_best_first() {
    let fruits = ["Banana", "Pineapple", "Apple", "Cherry"];
    let matcher = Matcher::new("app");
    let hits = matcher.rank(&fruits, |fruit| matcher.score(&[fruit]));

    assert_eq!(indices(&hits), [2, 1]);
    assert_eq!(
        hits[0].score,
        catalog_score("app", "Apple").expect("a match")
    );
    assert_eq!(
        hits[1].score,
        catalog_score("app", "Pineapple").expect("a match")
    );
}

#[test]
fn rank_puts_a_prefix_match_above_an_inner_one() {
    let titles = ["a long b title c", "zzz", "xabcx", "abcd"];
    let matcher = Matcher::new("abc");
    let hits = matcher.rank(&titles, |title| matcher.score(&[title]));
    assert_eq!(indices(&hits)[0], 3, "{hits:?}");
    assert!(!indices(&hits).contains(&1), "zzz does not match");
}

#[test]
fn rank_keeps_the_given_order_on_equal_scores() {
    let titles = ["copy one", "copy two", "copy three"];
    let matcher = Matcher::new("copy");
    let hits = matcher.rank(&titles, |title| matcher.score(&[title]));
    assert_eq!(indices(&hits), [0, 1, 2]);
    assert!(hits.iter().all(|hit| hit.score == hits[0].score));
}

#[test]
fn rank_of_a_blank_query_keeps_every_scored_item_in_order() {
    let titles = ["B", "A", "C"];
    let matcher = Matcher::new("  ");
    let hits = matcher.rank(&titles, |title| matcher.score(&[title]));
    assert_eq!(
        hits,
        [
            Hit { index: 0, score: 0 },
            Hit { index: 1, score: 0 },
            Hit { index: 2, score: 0 },
        ]
    );
}

#[test]
fn rank_leaves_out_what_the_closure_turns_down_even_for_a_blank_query() {
    let titles = ["keep", "", "keep too"];
    let matcher = Matcher::new("");
    let hits = matcher.rank(&titles, |title| {
        if title.is_empty() {
            None
        } else {
            matcher.score(&[title])
        }
    });
    assert_eq!(indices(&hits), [0, 2]);
}

#[test]
fn rank_takes_the_score_the_closure_gives() {
    // A caller adds its own bonus; the order follows the sum.
    let titles = ["Apple", "Pineapple"];
    let matcher = Matcher::new("app");
    let hits = matcher.rank(&titles, |title| {
        let bonus = if *title == "Pineapple" { 1_000 } else { 0 };
        matcher.score(&[title]).map(|score| score + bonus)
    });
    assert_eq!(indices(&hits), [1, 0]);
    assert_eq!(
        hits[0].score,
        catalog_score("app", "Pineapple").expect("a match") + 1_000
    );
}

#[test]
fn rank_of_no_items_is_empty() {
    let matcher = Matcher::new("a");
    let none: [&str; 0] = [];
    assert!(
        matcher
            .rank(&none, |title| matcher.score(&[title]))
            .is_empty()
    );
}

#[test]
fn rank_may_ask_for_highlights_inside_its_closure() {
    // The closure takes the matcher's scratch for each call; `rank`
    // itself holds none of it, or these calls would wait forever.
    let titles = ["Apple", "Banana"];
    let matcher = Matcher::new("ban");
    let mut lit = Vec::new();
    let hits = matcher.rank(&titles, |title| {
        let score = matcher.score(&[title])?;
        lit.push(matcher.highlights(title));
        Some(score)
    });
    assert_eq!(indices(&hits), [1]);
    assert_eq!(lit, [vec![0, 1, 2]]);
}

// --- highlights ------------------------------------------------------------------

#[test]
fn highlights_mark_the_matched_letters_in_utf16_units() {
    assert_eq!(Matcher::new("ban").highlights("Banana"), [0, 1, 2]);
}

#[test]
fn highlights_are_empty_when_the_shown_text_does_not_match_on_its_own() {
    // The item matches with its words spread over two texts, but neither
    // shown text holds every word.
    let matcher = Matcher::new("note groc");
    assert!(matcher.score(&["Note", "groceries"]).is_some());
    assert!(matcher.highlights("Note").is_empty());
    assert!(matcher.highlights("groceries").is_empty());
}

#[test]
fn highlights_mark_every_word_of_the_query() {
    let matcher = Matcher::new("note groc");
    assert_eq!(
        matcher.highlights("Note groceries"),
        [0, 1, 2, 3, 5, 6, 7, 8]
    );
}

#[test]
fn highlights_count_utf16_units_past_a_grapheme_of_several_chars() {
    // The thumbs-up with a skin tone is one grapheme of two chars, each
    // two UTF-16 units, so the matched letters start after five units.
    assert_eq!(
        Matcher::new("like").highlights("\u{1F44D}\u{1F3FD} Like"),
        [5, 6, 7, 8]
    );
}

#[test]
fn highlights_after_a_non_bmp_char_count_its_two_units() {
    assert_eq!(Matcher::new("app").highlights("😀 app"), [3, 4, 5]);
    // A non-BMP char that matches takes both of its units.
    assert_eq!(Matcher::new("𝒜b").highlights("x𝒜b"), [1, 2, 3]);
}

#[test]
fn highlights_count_a_combining_mark_as_a_char() {
    // `e` and a combining acute: every grapheme starts with an ASCII
    // char, the case in which the matcher reports byte offsets.
    assert_eq!(
        Matcher::new("tude").highlights("e\u{301}tude"),
        [2, 3, 4, 5]
    );
}

#[test]
fn a_matched_grapheme_lights_every_char_of_it() {
    let matcher = Matcher::new("cafe");
    assert_eq!(matcher.highlights("Caf\u{e9}"), [0, 1, 2, 3]);
    assert_eq!(matcher.highlights("Cafe\u{301} noir"), [0, 1, 2, 3, 4]);
}

#[test]
fn highlights_in_multibyte_text_count_chars_not_bytes() {
    // `ü` and `ß` take two bytes each but one UTF-16 unit.
    assert_eq!(Matcher::new("gru").highlights("Grüße"), [0, 1, 2]);
    assert_eq!(Matcher::new("e").highlights("Grüße"), [4]);
}

#[test]
fn highlights_point_into_the_cleaned_line_that_is_drawn() {
    let matcher = Matcher::new("app");
    let cleaned = ui::Line::sanitized("\u{202e}ap\u{0}p");
    assert_eq!(cleaned.as_str(), "app");
    assert_eq!(matcher.highlights(cleaned.as_str()), [0, 1, 2]);

    let long = ui::Line::sanitized(&format!("{} app", "x".repeat(300)));
    assert!(long.as_str().ends_with('…'));
    assert!(
        matcher.highlights(long.as_str()).is_empty(),
        "the cut took the match"
    );
}

#[test]
fn highlights_point_into_a_decorated_text() {
    let matcher = Matcher::new("crab");
    assert_eq!(matcher.highlights(":crab:"), [1, 2, 3, 4]);
    // A query that holds the decoration lights it too.
    assert_eq!(Matcher::new("crab:").highlights(":crab:"), [1, 2, 3, 4, 5]);
}

#[test]
fn highlights_of_a_block_count_its_line_breaks() {
    let block = ui::Block::sanitized("first\nsecond");
    assert_eq!(Matcher::new("sec").highlights(block.as_str()), [6, 7, 8]);
}

// --- sharing ---------------------------------------------------------------------

#[test]
fn a_matcher_can_go_into_a_row_source() {
    // A `RowSource`'s build closure must be `Send + Sync`, and it holds the
    // matcher to light the rows it builds.
    fn shareable<T: Send + Sync>(_: &T) {}
    let matcher = std::sync::Arc::new(Matcher::new("a"));
    shareable(&matcher);
    let rows = ui::RowSource::new(1, {
        let matcher = std::sync::Arc::clone(&matcher);
        move |range: std::ops::Range<usize>| {
            range
                .map(|_| matcher.highlights("abc"))
                .collect::<Vec<Vec<u32>>>()
        }
    });
    assert_eq!(rows.into_range(0..1), [vec![0]]);
}
