// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the matcher a gadget filters its lists with.

use crate::Never;
use crate::filter::{Fields, Filtered, MatchFields, filter_items, filter_list};
use crate::ui;

/// The texts of a row as a list item a view filters, so the tests can
/// build their items with the row builders.
struct RowTexts {
    title: String,
    subtitle: Option<String>,
    keywords: Vec<String>,
}

impl MatchFields for RowTexts {
    fn match_fields(&self) -> Option<Fields<'_>> {
        Some(Fields {
            title: &self.title,
            subtitle: self.subtitle.as_deref(),
            keywords: &self.keywords,
        })
    }
}

fn items(rows: Vec<ui::Item<Never>>) -> Vec<RowTexts> {
    rows.iter()
        .map(|row| RowTexts {
            title: row.title_text().to_owned(),
            subtitle: row.subtitle_text().map(str::to_owned),
            keywords: row.keyword_list().iter().map(|k| k.to_string()).collect(),
        })
        .collect()
}

fn titled(titles: &[&str]) -> Vec<RowTexts> {
    items(
        titles
            .iter()
            .map(|title| ui::item(*title, *title))
            .collect(),
    )
}

/// The item indices of each kept section, in the order shown.
fn shown(filtered: &Filtered) -> Vec<(usize, Vec<usize>)> {
    filtered
        .sections
        .iter()
        .map(|section| {
            let indices = section.items.iter().map(|item| item.index).collect();
            (section.section, indices)
        })
        .collect()
}

#[test]
fn a_title_match_keeps_the_item_and_highlights_the_matched_chars() {
    let items = titled(&["Apple", "Banana", "Cherry"]);
    let filtered = filter_list(&items, "ban");

    assert_eq!(shown(&filtered), [(0, vec![1])]);
    let banana = &filtered.sections[0].items[0];
    assert_eq!(banana.title_highlights, [0, 1, 2]);
    assert!(banana.subtitle_highlights.is_empty());
    assert!(!filtered.no_matches());
}

#[test]
fn a_subtitle_match_keeps_the_item_and_highlights_the_subtitle() {
    let items = items(vec![
        ui::item("note", "Note").subtitle("groceries"),
        ui::item("other", "Other"),
    ]);
    let filtered = filter_list(&items, "groc");

    assert_eq!(shown(&filtered), [(0, vec![0])]);
    let note = &filtered.sections[0].items[0];
    assert!(note.title_highlights.is_empty());
    assert_eq!(note.subtitle_highlights, [0, 1, 2, 3]);
}

#[test]
fn a_keyword_match_keeps_the_item_without_highlights() {
    let items = items(vec![
        ui::item("mail", "Mail").keywords(["inbox"]),
        ui::item("notes", "Notes"),
    ]);
    let filtered = filter_list(&items, "inbox");

    assert_eq!(shown(&filtered), [(0, vec![0])]);
    let mail = &filtered.sections[0].items[0];
    assert!(mail.title_highlights.is_empty());
    assert!(mail.subtitle_highlights.is_empty());
}

#[test]
fn words_of_the_query_may_match_different_fields() {
    let items = items(vec![
        ui::item("note", "Note").subtitle("groceries"),
        ui::item("other", "Other").subtitle("groceries"),
    ]);
    let filtered = filter_list(&items, "note groc");

    assert_eq!(shown(&filtered), [(0, vec![0])]);
}

#[test]
fn items_are_ordered_by_score_inside_each_section() {
    let items = titled(&["a long b title c", "abc", "zzz", "xabcx", "abcd"]);
    let sections = vec![0..2, 2..5];
    let filtered = filter_items(&sections, &items, "abc");

    let shown = shown(&filtered);
    assert_eq!(shown[0], (0, vec![1, 0]));
    assert_eq!(shown[1].0, 1);
    assert_eq!(shown[1].1.len(), 2, "zzz does not match");
    assert_eq!(shown[1].1[0], 4, "a prefix match ranks above an inner one");
}

#[test]
fn equal_scores_keep_the_gadget_order() {
    let items = titled(&["copy one", "copy two", "copy three"]);
    let filtered = filter_list(&items, "copy");

    assert_eq!(shown(&filtered), [(0, vec![0, 1, 2])]);
}

#[test]
fn a_section_without_a_match_is_left_out() {
    let items = titled(&["Apple", "Avocado", "Banana", "Blueberry"]);
    let sections = vec![0..2, 2..4];
    let filtered = filter_items(&sections, &items, "blue");

    assert_eq!(shown(&filtered), [(1, vec![3])]);
}

#[test]
fn highlights_count_utf16_units_past_a_grapheme_of_several_chars() {
    // The thumbs-up with a skin tone is one grapheme of two chars, each
    // two UTF-16 units, so the matched letters start after five units.
    let items = titled(&["\u{1F44D}\u{1F3FD} Like"]);
    let filtered = filter_list(&items, "like");

    assert_eq!(filtered.sections[0].items[0].title_highlights, [5, 6, 7, 8]);
}

#[test]
fn a_decomposed_accent_counts_its_combining_mark_as_a_char() {
    // `e` and a combining acute: every grapheme starts with an ASCII
    // char, the case in which the matcher reports byte offsets.
    let items = titled(&["e\u{301}tude"]);
    let filtered = filter_list(&items, "tude");

    assert_eq!(filtered.sections[0].items[0].title_highlights, [2, 3, 4, 5]);
}

#[test]
fn a_matched_grapheme_highlights_every_char_of_it() {
    let items = titled(&["Caf\u{e9}", "Cafe\u{301} noir"]);
    let filtered = filter_list(&items, "cafe");

    let highlights: Vec<&[u32]> = filtered.sections[0]
        .items
        .iter()
        .map(|item| item.title_highlights.as_slice())
        .collect();
    assert!(
        highlights.contains(&[0, 1, 2, 3].as_slice()),
        "{highlights:?}"
    );
    assert!(
        highlights.contains(&[0, 1, 2, 3, 4].as_slice()),
        "{highlights:?}"
    );
}

#[test]
fn an_empty_query_shows_the_collection_as_sent() {
    let items = titled(&["Banana", "Apple", "Cherry"]);
    let sections = vec![0..1, 1..3];
    for query in ["", "   "] {
        let filtered = filter_items(&sections, &items, query);

        assert_eq!(
            shown(&filtered),
            [(0, vec![0]), (1, vec![1, 2])],
            "{query:?}"
        );
        assert!(
            filtered
                .sections
                .iter()
                .flat_map(|section| &section.items)
                .all(|item| item.title_highlights.is_empty()
                    && item.subtitle_highlights.is_empty())
        );
    }
}

#[test]
fn nothing_matching_reports_no_matches() {
    let items = titled(&["Apple", "Banana"]);
    let filtered = filter_list(&items, "xyz");

    assert!(filtered.sections.is_empty());
    assert!(filtered.no_matches());
}

#[test]
fn an_empty_collection_never_reports_no_matches() {
    // The gadget's own empty state stands for a list that was empty
    // before any filtering.
    for query in ["", "a"] {
        let filtered = filter_items::<RowTexts>(&[], &[], query);
        assert!(filtered.sections.is_empty());
        assert!(!filtered.no_matches(), "{query:?}");
    }
}

// --- ranking a search's rows ---------------------------------------------------------

/// The keys of ranked rows, best first.
fn ranked_keys(ranked: &[crate::Scored<Never>]) -> Vec<&str> {
    ranked.iter().map(|row| row.item.key()).collect()
}

#[test]
fn rank_orders_matching_rows_by_score_and_drops_the_rest() {
    let rows = ["Banana", "Pineapple", "Apple"].map(|title| ui::item::<Never>(title, title));
    let ranked = ui::rank("app", rows);
    assert_eq!(ranked_keys(&ranked), ["Apple", "Pineapple"]);
    assert!(ranked[0].score > ranked[1].score);
    assert_eq!(ranked[0].item.title_highlight_offsets(), [0, 1, 2]);
}

#[test]
fn rank_scores_on_the_scale_of_the_host_s_catalog() {
    use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
    use nucleo_matcher::{Config, Matcher, Utf32Str};

    let ranked = ui::rank("app", [ui::item::<Never>("a", "Apple")]);
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let pattern = Pattern::parse("app", CaseMatching::Smart, Normalization::Smart);
    let expected = pattern
        .score(Utf32Str::new("Apple", &mut Vec::new()), &mut matcher)
        .expect("a match");
    assert_eq!(ranked[0].score, expected);
}

#[test]
fn rank_highlights_the_subtitle_and_keeps_a_keyword_match_without_highlights() {
    let rows = [
        ui::item::<Never>("sub", "Fruit").subtitle("A green apple"),
        ui::item::<Never>("kw", "Fruit").keywords(["apple"]),
    ];
    let ranked = ui::rank("apple", rows);
    let sub = ranked
        .iter()
        .find(|row| row.item.key() == "sub")
        .expect("kept");
    assert_eq!(sub.item.subtitle_highlight_offsets(), [8, 9, 10, 11, 12]);
    let keyword = ranked
        .iter()
        .find(|row| row.item.key() == "kw")
        .expect("kept");
    assert!(keyword.item.title_highlight_offsets().is_empty());
}

#[test]
fn rank_counts_highlights_in_utf16_units_of_the_cleaned_title() {
    let ranked = ui::rank("app", [ui::item::<Never>("e", "😀 app")]);
    assert_eq!(ranked[0].item.title_highlight_offsets(), [3, 4, 5]);
}

#[test]
fn rank_matches_the_texts_as_the_row_cleaned_and_cut_them() {
    let long_title = format!("app {}", "x".repeat(300));
    let rows = [
        ui::item::<Never>("bidi", "\u{202e}ap\u{0}p"),
        ui::item::<Never>("long", long_title.as_str()),
        ui::item::<Never>("sub", "Fruit").subtitle("green\u{200b} app"),
        ui::item::<Never>("kw", "Fruit").keywords(["ap\u{7f}p"]),
    ];
    let ranked = ui::rank("app", rows);

    let highlights: Vec<(&str, &[u32], &[u32])> = ranked
        .iter()
        .map(|row| {
            (
                row.item.key(),
                row.item.title_highlight_offsets(),
                row.item.subtitle_highlight_offsets(),
            )
        })
        .collect();
    assert_eq!(
        highlights,
        [
            ("bidi", &[0, 1, 2][..], &[][..]),
            ("long", &[0, 1, 2][..], &[][..]),
            ("sub", &[][..], &[6, 7, 8][..]),
            ("kw", &[][..], &[][..]),
        ]
    );
    assert_eq!(ranked[1].item.title_text().chars().count(), 256);
    assert!(ranked[1].item.title_text().ends_with('…'));
}

#[test]
fn rank_of_a_blank_query_keeps_every_row_in_order_without_highlights() {
    let rows = ["B", "A"].map(|title| ui::item::<Never>(title, title));
    let ranked = ui::rank("  ", rows);
    assert_eq!(ranked_keys(&ranked), ["B", "A"]);
    assert!(ranked.iter().all(|row| row.score == 0));
}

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
