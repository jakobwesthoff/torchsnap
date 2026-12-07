// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rows of the search tables that one parsed line yields.
//!
//! A term is a synonym folded to its key. Its alternative spellings and
//! abbreviations are terms of their own, flagged, so a search for the old
//! spelling finds the entry. A term of several words also puts each word
//! after the first into the word table, which is how a search for `fast`
//! finds `run fast`. The first word needs no row: the term's own key
//! starts with it.

use std::collections::HashSet;

use crate::fold::fold;
use crate::parser::{ParsedLine, Part};

/// The term is an alternative spelling of the synonym it belongs to.
pub const FLAG_ALTERNATIVE: i64 = 1;
/// The term is an abbreviation or symbol of the synonym it belongs to.
pub const FLAG_ABBREVIATION: i64 = 2;
/// The synonym is a sentence: it ends in `.`, `!` or `?`.
pub const FLAG_SENTENCE: i64 = 4;
/// The key differs from the unfiltered fold of the text, so the search
/// recomputes the unfiltered form to rank a hit on the full wording.
pub const FLAG_FILTERED: i64 = 8;

/// The side of the line a term comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    German = 0,
    English = 1,
}

/// The kinds of term, in the order the search wants them.
pub const KIND_SENTENCE: i64 = 0;
pub const KIND_PHRASE: i64 = 1;
pub const KIND_HEADWORD: i64 = 2;

/// One row of the term table, without its generation and entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermRow {
    pub key: String,
    pub part: usize,
    pub language: Language,
    /// The index of the synonym in its part.
    pub synonym: usize,
    /// How many synonyms the part has.
    pub synonyms: usize,
    pub flags: i64,
}

impl TermRow {
    /// A sentence ranks below every phrase, a phrase below a headword.
    pub fn kind(&self) -> i64 {
        if self.flags & FLAG_SENTENCE != 0 {
            KIND_SENTENCE
        } else if self.part == 0 {
            KIND_HEADWORD
        } else {
            KIND_PHRASE
        }
    }
}

/// The terms of one line, each key once for its part and language.
pub fn terms_of(line: &ParsedLine) -> Vec<TermRow> {
    let mut terms = Vec::new();
    let mut seen = HashSet::new();
    for (language, parts) in [
        (Language::German, &line.german),
        (Language::English, &line.english),
    ] {
        for (part_index, part) in parts.iter().enumerate() {
            terms_of_part(part_index, part, language, &mut seen, &mut terms);
        }
    }
    terms
}

fn terms_of_part(
    part_index: usize,
    part: &Part,
    language: Language,
    seen: &mut HashSet<(Language, usize, String)>,
    terms: &mut Vec<TermRow>,
) {
    let synonyms = part.synonyms.len();
    let mut add = |text: &str, synonym: usize, flags: i64| {
        let Some(folded) = fold(text) else {
            return;
        };
        let flags = flags | if folded.filtered { FLAG_FILTERED } else { 0 };
        if seen.insert((language, part_index, folded.key.clone())) {
            terms.push(TermRow {
                key: folded.key,
                part: part_index,
                language,
                synonym,
                synonyms,
                flags,
            });
        }
    };
    for (index, synonym) in part.synonyms.iter().enumerate() {
        let sentence = if synonym.plain.ends_with(['.', '!', '?']) {
            FLAG_SENTENCE
        } else {
            0
        };
        add(&synonym.plain, index, sentence);
        for spelling in &synonym.alternatives {
            add(spelling, index, FLAG_ALTERNATIVE);
        }
        for abbreviation in &synonym.abbreviations {
            add(abbreviation, index, FLAG_ABBREVIATION);
        }
    }
}

/// The words of a key after the first, with their positions (the first
/// word is position 0).
pub fn inner_words(key: &str) -> impl Iterator<Item = (usize, &str)> {
    key.split(' ').enumerate().skip(1)
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
