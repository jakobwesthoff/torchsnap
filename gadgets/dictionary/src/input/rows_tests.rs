// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::input::parser::parse_line;

fn terms(line: &str) -> Vec<TermRow> {
    terms_of(&parse_line(line).expect("the line is well formed"))
}

fn keys(terms: &[TermRow], language: Language) -> Vec<(&str, usize)> {
    terms
        .iter()
        .filter(|term| term.language == language)
        .map(|term| (term.key.as_str(), term.part))
        .collect()
}

#[test]
fn a_synonym_is_a_term_of_its_part_and_language() {
    let terms = terms("Haus {n}; Heim {n} | Häuser {pl} :: house; home | houses");
    assert_eq!(
        keys(&terms, Language::German),
        [("haus", 0), ("heim", 0), ("hauser", 1)]
    );
    assert_eq!(
        keys(&terms, Language::English),
        [("house", 0), ("home", 0), ("houses", 1)]
    );
}

#[test]
fn the_synonym_index_counts_inside_the_part() {
    let terms = terms("a; b; c :: x");
    let indices: Vec<usize> = terms.iter().map(|term| term.synonym).collect();
    assert_eq!(indices, [0, 1, 2, 0]);
}

#[test]
fn a_term_is_a_headword_a_phrase_or_a_sentence() {
    let terms = terms("a | b | Er lief. :: c | d | He ran.");
    let kinds: Vec<TermKind> = terms.iter().map(TermRow::kind).collect();
    assert_eq!(
        kinds,
        [
            TermKind::Headword,
            TermKind::Phrase,
            TermKind::Sentence,
            TermKind::Headword,
            TermKind::Phrase,
            TermKind::Sentence
        ]
    );
}

#[test]
fn the_kinds_are_stored_as_their_numbers_in_the_order_the_search_wants_them() {
    assert_eq!(i64::from(TermKind::Sentence), 0);
    assert_eq!(i64::from(TermKind::Phrase), 1);
    assert_eq!(i64::from(TermKind::Headword), 2);
}

#[test]
fn a_sentence_in_the_first_part_is_still_a_sentence() {
    let terms = terms("Hallo. :: Hello.");
    assert_eq!(terms[0].kind(), TermKind::Sentence);
}

#[test]
fn a_term_knows_how_many_synonyms_its_part_has() {
    let terms = terms("a; b; c | d :: x | y; z");
    let counts: Vec<usize> = terms.iter().map(|term| term.synonyms).collect();
    assert_eq!(counts, [3, 3, 3, 1, 1, 2, 2]);
}

#[test]
fn markup_is_not_part_of_the_key() {
    let terms = terms("Schloss {n} (Schließmechanismus) [arch.] :: lock (locking mechanism)");
    assert_eq!(keys(&terms, Language::German), [("schloss", 0)]);
    assert_eq!(keys(&terms, Language::English), [("lock", 0)]);
}

#[test]
fn an_alternative_spelling_is_a_flagged_term_of_the_same_synonym() {
    let terms = terms("Fighten {n} <Fiten> :: x");
    let alternative = &terms[1];
    assert_eq!(alternative.key, "fiten");
    assert_eq!(alternative.flags & FLAG_ALTERNATIVE, FLAG_ALTERNATIVE);
    assert_eq!(alternative.synonym, 0);
    assert_eq!(terms[0].flags & FLAG_ALTERNATIVE, 0);
}

#[test]
fn an_abbreviation_is_a_flagged_term_and_leaves_the_key() {
    let terms = terms("Qualitätsmanagement {n} /QM/ :: x");
    assert_eq!(terms[0].key, "qualitatsmanagement");
    assert_eq!(terms[1].key, "qm");
    assert_eq!(terms[1].flags & FLAG_ABBREVIATION, FLAG_ABBREVIATION);
}

#[test]
fn a_symbol_alone_is_a_term_through_its_abbreviation() {
    let terms = terms("/:-)/ :: smiley");
    assert_eq!(keys(&terms, Language::German), [(":-)", 0)]);
}

#[test]
fn a_sentence_is_flagged_by_its_final_mark() {
    for sentence in ["Er lief.", "Lief er?", "Lauf!"] {
        let terms = terms(&format!("{sentence} :: x"));
        assert_eq!(terms[0].flags & FLAG_SENTENCE, FLAG_SENTENCE, "{sentence}");
    }
    let terms = terms("Er lief :: x");
    assert_eq!(terms[0].flags & FLAG_SENTENCE, 0);
}

#[test]
fn a_filtered_key_carries_no_flag_of_its_own() {
    let terms = terms("sich freuen | freuen :: to be glad | glad");
    assert_eq!(terms[0].key, "freuen");
    assert_eq!(terms[0].flags, 0);
    assert_eq!(terms[1].flags, 0);
    assert_eq!(terms[2].key, "be glad");
}

#[test]
fn a_key_that_repeats_in_a_part_is_stored_once_with_the_first_synonym() {
    let terms = terms("Haus; haus; HAUS :: x");
    assert_eq!(keys(&terms, Language::German), [("haus", 0)]);
}

#[test]
fn the_same_key_in_another_part_or_language_is_another_term() {
    let terms = terms("Hotel | Hotel :: hotel | hotel");
    assert_eq!(terms.len(), 4);
}

#[test]
fn a_synonym_with_nothing_to_look_up_has_no_term() {
    let terms = terms("jdn./etw. | (nur ein Kommentar) :: x | y");
    assert_eq!(keys(&terms, Language::German), Vec::<(&str, usize)>::new());
    assert_eq!(keys(&terms, Language::English).len(), 2);
}

#[test]
fn no_key_is_empty() {
    let terms = terms("a … b | … | {n} | /…/ :: … | x | y | z");
    assert!(terms.iter().all(|term| !term.key.is_empty()));
}

#[test]
fn inner_words_start_at_the_second_word() {
    let words: Vec<_> = inner_words("run fast now").collect();
    assert_eq!(words, [(1, "fast"), (2, "now")]);
}

#[test]
fn a_single_word_has_no_inner_words() {
    assert_eq!(inner_words("haus").count(), 0);
}
