// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The typed query as MATCH expressions of the two full-text indexes.
//!
//! The argument of MATCH is a query language, so a bare `-`, `.`, `(`, `"`
//! or `:` is a syntax error or means something other than what the user
//! typed. Clipboard histories are full of URLs, paths and code. The query
//! is therefore split at everything that is no letter or digit, and each
//! term is quoted, which also makes `AND`, `OR`, `NOT` and `NEAR` plain
//! words.

/// The shortest term the trigram index can look up.
const MIN_FRAGMENT_CHARS: usize = 3;

/// Whether `c` separates two terms. A query is split at such characters.
pub fn is_separator(c: char) -> bool {
    !c.is_alphanumeric()
}

/// Whether `c` is in the range of the combining accents. Both indexes drop
/// the accents among them, so the index text keeps them and a query leaves
/// them out. An accent is then found alike as a mark of its own and as part of
/// its letter.
pub fn is_accent_mark(c: char) -> bool {
    ('\u{300}'..='\u{331}').contains(&c)
}

/// The terms of a query, ANDed within each expression. A query without a
/// letter or digit has neither and filters nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchTerms {
    /// For the trigram index, which finds a term anywhere in a word.
    pub fragments: Option<String>,
    /// For the word index, which finds the terms too short for trigrams at
    /// the start of a word.
    pub words: Option<String>,
}

pub fn match_terms(query: &str) -> MatchTerms {
    let mut fragments = Vec::new();
    let mut words = Vec::new();
    let query: String = query.chars().filter(|&c| !is_accent_mark(c)).collect();
    for term in query.split(is_separator) {
        match term.chars().count() {
            0 => {}
            length if length < MIN_FRAGMENT_CHARS => words.push(format!("\"{term}\"*")),
            _ => fragments.push(format!("\"{term}\"")),
        }
    }
    let expression = |terms: Vec<String>| (!terms.is_empty()).then(|| terms.join(" "));
    MatchTerms {
        fragments: expression(fragments),
        words: expression(words),
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
