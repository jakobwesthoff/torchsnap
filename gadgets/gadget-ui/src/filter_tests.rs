// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the matcher that filters a list the gadget sent whole.

use std::ops::Range;

use crate::filter::{Filtered, filter_items};
use crate::ui::{self, Caps, ValidItem};
use crate::{Icon, Never};

/// Valid rows built the way the host gets them: encoded, then passed
/// through the validator.
fn items(rows: Vec<ui::Item<Never>>) -> Vec<ValidItem<Icon>> {
    let scored: Vec<_> = rows.into_iter().map(|row| row.scored(0)).collect();
    let encoded = ui::encode_results(&scored, |_| unreachable!("no actions"));
    ui::validate_results(&encoded.tree, &Caps::HOST)
        .expect("valid rows")
        .value
        .into_items()
}

fn titled(titles: &[&str]) -> Vec<ValidItem<Icon>> {
    items(
        titles
            .iter()
            .map(|title| ui::item(*title, *title))
            .collect(),
    )
}

fn one_section(items: &[ValidItem<Icon>]) -> Vec<Range<usize>> {
    std::iter::once(0..items.len()).collect()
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
    let filtered = filter_items(&one_section(&items), &items, "ban");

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
    let filtered = filter_items(&one_section(&items), &items, "groc");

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
    let filtered = filter_items(&one_section(&items), &items, "inbox");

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
    let filtered = filter_items(&one_section(&items), &items, "note groc");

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
    let filtered = filter_items(&one_section(&items), &items, "copy");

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
fn highlights_count_chars_when_a_grapheme_holds_several() {
    // The thumbs-up with a skin tone is two chars and one grapheme, so
    // the matched letters sit one char further than their grapheme
    // position.
    let items = titled(&["\u{1F44D}\u{1F3FD} Like"]);
    let filtered = filter_items(&one_section(&items), &items, "like");

    assert_eq!(filtered.sections[0].items[0].title_highlights, [3, 4, 5, 6]);
}

#[test]
fn a_decomposed_accent_counts_its_combining_mark_as_a_char() {
    // `e` and a combining acute: every grapheme starts with an ASCII
    // char, the case in which the matcher reports byte offsets.
    let items = titled(&["e\u{301}tude"]);
    let filtered = filter_items(&one_section(&items), &items, "tude");

    assert_eq!(filtered.sections[0].items[0].title_highlights, [2, 3, 4, 5]);
}

#[test]
fn a_matched_grapheme_highlights_every_char_of_it() {
    let items = titled(&["Caf\u{e9}", "Cafe\u{301} noir"]);
    let filtered = filter_items(&one_section(&items), &items, "cafe");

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
    let filtered = filter_items(&one_section(&items), &items, "xyz");

    assert!(filtered.sections.is_empty());
    assert!(filtered.no_matches());
}

#[test]
fn an_empty_collection_never_reports_no_matches() {
    // The gadget's own empty state stands for a list that was empty
    // before any filtering.
    for query in ["", "a"] {
        let filtered = filter_items::<ValidItem<Icon>>(&[], &[], query);
        assert!(filtered.sections.is_empty());
        assert!(!filtered.no_matches(), "{query:?}");
    }
}
