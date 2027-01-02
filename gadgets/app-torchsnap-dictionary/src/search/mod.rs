// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The search over the imported tables.
//!
//! The query is folded like a stored key. A hit is one part of one entry,
//! found by the first class that matches it. The classes run one after
//! another until the limit is reached, so a query with many exact hits
//! never pays for the prefix ranges behind them:
//!
//! 1. the key of a headword (the first part of a line) equals the query
//! 2. the key of a form or phrase (a later part) equals the query
//! 3. a headword key starts with the query
//! 4. a phrase key starts with the query
//! 5. a word inside a headword key starts with the query
//! 6. a word inside a phrase key starts with the query
//! 7. a sentence starts with the query
//! 8. a word inside a sentence starts with the query
//!
//! Inside the exact classes the order is by tie-breaks: a hit that spells
//! the query as typed comes first, then one that only matches the
//! unfiltered fold ("sich freuen" for "sich freuen"), then the first
//! synonym of its part before a later one, fewer synonyms before more, the
//! shorter entry, and the line of the file. The prefix and word classes
//! come in key order, so `abandon` comes before `abc` for the query `ab`.
//! A class that finds mostly parts it has found before reads on until its
//! room is full or its range is used up.
//!
//! A query that spells an umlaut as `ae`, `oe` or `ue` runs the classes a
//! second time with the plain vowel, below the direct hits.
//!
//! Every read filters on the active generation, which one search reads
//! before the first class.

pub mod display;
mod lookup;

use std::time::Duration;

pub use lookup::{prefix_upper_bound, search, umlaut_variant};

/// The most hits a view shows.
pub const MAX_HITS: usize = 1000;

/// How many hits a search looks for. One more than the view shows, so the
/// view knows that there are more.
pub const SEARCH_LIMIT: usize = MAX_HITS + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    ExactHeadword,
    ExactPhrase,
    PrefixHeadword,
    PrefixPhrase,
    InnerWordHeadword,
    InnerWordPhrase,
    SentencePrefix,
    SentenceInnerWord,
}

/// One part of one entry that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub entry_id: i64,
    pub part: i64,
    /// The side of the line that matched: 0 German, 1 English. A part that
    /// matches on both sides is one hit with the German side.
    pub language: i64,
    pub class: Class,
    /// The hit came from the second lookup with `ae`, `oe` and `ue` as the
    /// plain vowels, so the folded query is not what its key holds.
    pub variant: bool,
}

/// How long a class took and what it brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassTrace {
    pub class: Class,
    pub variant: bool,
    pub rows: usize,
    pub time: Duration,
}

#[derive(Debug, Default)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    pub trace: Vec<ClassTrace>,
}
