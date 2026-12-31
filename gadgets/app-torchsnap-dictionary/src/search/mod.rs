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

use std::collections::HashSet;
use std::time::{Duration, Instant};

use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::input::fold::{fold, fold_unfiltered};
use crate::input::parser::{collapse_whitespace, parse_side};
use crate::input::rows::TermKind;
use crate::sql::{SqlError, SqlValue, meta_get};

/// The most hits a view shows.
pub const MAX_HITS: usize = 1000;

/// How many hits a search looks for. One more than the view shows, so the
/// view knows that there are more.
pub const SEARCH_LIMIT: usize = MAX_HITS + 1;

/// The most rows an exact class gets back. SQLite reads and sorts every
/// term with the key before this limit applies, so it bounds only the rows
/// the gadget parses and sorts by spelling.
const MAX_EXACT_ROWS: usize = 3000;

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Matching {
    Exact,
    Prefix,
    InnerWord,
}

const CLASSES: [(Class, TermKind, Matching); 8] = [
    (Class::ExactHeadword, TermKind::Headword, Matching::Exact),
    (Class::ExactPhrase, TermKind::Phrase, Matching::Exact),
    (Class::PrefixHeadword, TermKind::Headword, Matching::Prefix),
    (Class::PrefixPhrase, TermKind::Phrase, Matching::Prefix),
    (
        Class::InnerWordHeadword,
        TermKind::Headword,
        Matching::InnerWord,
    ),
    (
        Class::InnerWordPhrase,
        TermKind::Phrase,
        Matching::InnerWord,
    ),
    (Class::SentencePrefix, TermKind::Sentence, Matching::Prefix),
    (
        Class::SentenceInnerWord,
        TermKind::Sentence,
        Matching::InnerWord,
    ),
];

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

/// How long a class took and what it brought, for the measurement.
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

/// The upper end of the keys that start with `prefix`: the prefix with its
/// last character raised by one. A last character that cannot be raised
/// is dropped, since every key that starts with the prefix is also below
/// the raised character before it. `None` when nothing can be raised, and
/// every key from the prefix on may start with it.
pub fn prefix_upper_bound(prefix: &str) -> Option<String> {
    let mut bound = prefix.to_owned();
    loop {
        let last = bound.pop()?;
        let mut next = u32::from(last) + 1;
        // The code points between the surrogates are no characters.
        if (0xD800..0xE000).contains(&next) {
            next = 0xE000;
        }
        if let Some(raised) = char::from_u32(next) {
            bound.push(raised);
            return Some(bound);
        }
    }
}

/// The query with each `ae`, `oe` and `ue` written as the plain vowel, or
/// `None` when it has none of them. One pass, so the `e` of a pair is not
/// part of a second pair.
pub fn umlaut_variant(key: &str) -> Option<String> {
    let mut variant = String::with_capacity(key.len());
    let mut characters = key.chars().peekable();
    while let Some(character) = characters.next() {
        variant.push(character);
        if matches!(character, 'a' | 'o' | 'u') {
            characters.next_if_eq(&'e');
        }
    }
    (variant != key).then_some(variant)
}

/// What the query looks like as typed, for the tie-breaks of the exact
/// classes.
struct Typed {
    /// Lowercase, whitespace collapsed, nothing else changed.
    lowercase: String,
    /// The character layer of the fold alone.
    unfiltered: String,
}

/// The hits for `query`, at most `limit`. Empty when no dictionary is
/// installed or the query has nothing to look up.
pub fn search(db: &SqlHandle, query: &str, limit: usize) -> Result<SearchResult, SqlError> {
    let mut result = SearchResult::default();
    let Some(folded) = fold(query) else {
        return Ok(result);
    };
    let Some(generation) =
        meta_get(db, crate::import::META_ACTIVE_GEN)?.and_then(|text| text.parse::<i64>().ok())
    else {
        return Ok(result);
    };
    let mut lookup = Lookup {
        db,
        generation,
        limit,
        typed: Typed {
            lowercase: collapse_whitespace(query).to_lowercase(),
            unfiltered: fold_unfiltered(query),
        },
        seen: HashSet::new(),
        hits: Vec::new(),
    };
    let mut keys = vec![(folded.key.clone(), false)];
    if let Some(variant) = umlaut_variant(&folded.key) {
        keys.push((variant, true));
    }
    for (key, variant) in keys {
        for (class, kind, matching) in CLASSES {
            if lookup.hits.len() >= limit {
                break;
            }
            // The words of the word table are single words.
            if matching == Matching::InnerWord && key.contains(' ') {
                continue;
            }
            let started = Instant::now();
            let rows = lookup.run_class(class, kind, matching, &key, variant)?;
            result.trace.push(ClassTrace {
                class,
                variant,
                rows,
                time: started.elapsed(),
            });
        }
    }
    result.hits = lookup.hits;
    Ok(result)
}

/// What the classes of one search share.
struct Lookup<'a> {
    db: &'a SqlHandle,
    generation: i64,
    limit: usize,
    typed: Typed,
    /// The parts that are hits already, so a later class skips them.
    seen: HashSet<(i64, i64)>,
    hits: Vec<Hit>,
}

/// A row of a class before it is a hit.
struct Candidate {
    entry_id: i64,
    part: i64,
    language: i64,
    /// How well the spelling of the matched synonym is the query as typed:
    /// 0 the same words, 1 the same after the character layer of the fold,
    /// 2 neither.
    spelling: u8,
}

impl Lookup<'_> {
    /// Runs one class and adds its new hits. Returns the rows it read.
    fn run_class(
        &mut self,
        class: Class,
        kind: TermKind,
        matching: Matching,
        key: &str,
        variant: bool,
    ) -> Result<usize, SqlError> {
        let mut read = 0;
        let mut after = None;
        loop {
            let room = self.limit - self.hits.len();
            if room == 0 {
                break;
            }
            // Two hits of one part on both sides are one hit, so a few more
            // rows than the room are read.
            let rows_wanted = room * 2;
            let (candidates, last) = match matching {
                // The exact classes sort what they read, so they read once.
                Matching::Exact => {
                    let candidates = self.exact(kind, key, rows_wanted.min(MAX_EXACT_ROWS))?;
                    (candidates, None)
                }
                Matching::Prefix => self.range(
                    "term",
                    kind,
                    key,
                    kind == TermKind::Sentence,
                    after.as_ref(),
                    rows_wanted,
                )?,
                Matching::InnerWord => {
                    self.range("word", kind, key, true, after.as_ref(), rows_wanted)?
                }
            };
            let batch = candidates.len();
            read += batch;
            for candidate in candidates {
                if self.hits.len() >= self.limit {
                    break;
                }
                if self.seen.insert((candidate.entry_id, candidate.part)) {
                    self.hits.push(Hit {
                        entry_id: candidate.entry_id,
                        part: candidate.part,
                        language: candidate.language,
                        class,
                        variant,
                    });
                }
            }
            // Rows that were duplicates of earlier hits leave room, so a
            // range with rows left is read on from the last row read. A
            // short read, or an exact class, is the end.
            after = last;
            if after.is_none() || batch < rows_wanted {
                break;
            }
        }
        Ok(read)
    }

    /// The terms whose key is `key`, ordered by the tie-breaks.
    fn exact(&self, kind: TermKind, key: &str, rows: usize) -> Result<Vec<Candidate>, SqlError> {
        let found = self.db.query(
            "SELECT t.entry_id, t.part, t.lang, t.synonym, e.de, e.en \
             FROM term t JOIN entry e ON e.id = t.entry_id \
             WHERE t.gen = ? AND t.kind = ? AND t.key = ? \
             ORDER BY (t.flags & 3), t.synonym, t.synonyms, \
                      length(e.de) + length(e.en), e.line, t.lang \
             LIMIT ?",
            &[
                SqlValue::Integer(self.generation),
                SqlValue::Integer(i64::from(kind)),
                SqlValue::Text(key.to_owned()),
                SqlValue::Integer(rows as i64),
            ],
        )?;
        let mut candidates: Vec<Candidate> = found
            .iter()
            .filter_map(|row| {
                let (entry_id, part, language, synonym) = (
                    row.integer(0)?,
                    row.integer(1)?,
                    row.integer(2)?,
                    row.integer(3)?,
                );
                let (german, english) = (row.text(4)?, row.text(5)?);
                let side = if language == 0 { german } else { english };
                Some(Candidate {
                    entry_id,
                    part,
                    language,
                    spelling: self.spelling(side, part, synonym),
                })
            })
            .collect();
        // Stable, so the order of the tie-breaks holds inside a level.
        candidates.sort_by_key(|candidate| candidate.spelling);
        Ok(candidates)
    }

    /// How the synonym spells the query as typed.
    fn spelling(&self, side: &str, part: i64, synonym: i64) -> u8 {
        let parts = parse_side(side);
        let plain = usize::try_from(part)
            .ok()
            .and_then(|part| parts.get(part))
            .zip(usize::try_from(synonym).ok())
            .and_then(|(part, synonym)| part.synonyms.get(synonym))
            .map(|synonym| synonym.plain.as_str());
        match plain {
            Some(plain) if plain.to_lowercase() == self.typed.lowercase => 0,
            Some(plain) if fold_unfiltered(plain) == self.typed.unfiltered => 1,
            _ => 2,
        }
    }

    /// The statement and parameters of one read of [`Lookup::range`].
    fn range_statement(
        &self,
        table: &str,
        kind: TermKind,
        key: &str,
        with_key: bool,
        after: Option<&RangePosition>,
        rows: usize,
    ) -> (String, Vec<SqlValue>) {
        let mut params = vec![
            SqlValue::Integer(self.generation),
            SqlValue::Integer(i64::from(kind)),
        ];
        // A read that goes on has no lower bound on the key alone. SQLite
        // would start at that bound and walk over every row read before,
        // while the row value below leads it to the last one.
        let lower = match after {
            Some(_) => "",
            None => {
                params.push(SqlValue::Text(key.to_owned()));
                if with_key {
                    " AND key >= ?"
                } else {
                    " AND key > ?"
                }
            }
        };
        let upper = match prefix_upper_bound(key) {
            Some(bound) => {
                params.push(SqlValue::Text(bound));
                " AND key < ?"
            }
            None => "",
        };
        // The primary key of both tables starts with these columns, and the
        // word table's last column only tells apart the places of one word
        // in one key, which are one hit.
        let resume = match after {
            Some(position) => {
                params.extend([
                    SqlValue::Text(position.key.clone()),
                    SqlValue::Integer(position.part),
                    SqlValue::Integer(position.entry_id),
                    SqlValue::Integer(position.language),
                ]);
                " AND (key, part, entry_id, lang) > (?, ?, ?, ?)"
            }
            None => "",
        };
        params.push(SqlValue::Integer(rows as i64));
        let sql = format!(
            "SELECT entry_id, part, lang, key FROM {table} \
             WHERE gen = ? AND kind = ?{lower}{upper}{resume} \
             ORDER BY key, part, entry_id, lang LIMIT ?"
        );
        (sql, params)
    }

    /// The rows of `table` whose key starts with `key`, in index order, and
    /// the position of the last one. The key itself is left out of the term
    /// table's range, since the exact classes took it, unless `with_key`
    /// asks for it. A read goes on after the row `after` names.
    fn range(
        &self,
        table: &str,
        kind: TermKind,
        key: &str,
        with_key: bool,
        after: Option<&RangePosition>,
        rows: usize,
    ) -> Result<(Vec<Candidate>, Option<RangePosition>), SqlError> {
        let (sql, params) = self.range_statement(table, kind, key, with_key, after, rows);
        let found = self.db.query(&sql, &params)?;
        let candidates = found
            .iter()
            .filter_map(|row| {
                Some(Candidate {
                    entry_id: row.integer(0)?,
                    part: row.integer(1)?,
                    language: row.integer(2)?,
                    spelling: 2,
                })
            })
            .collect();
        let last = found.last().and_then(|row| {
            Some(RangePosition {
                entry_id: row.integer(0)?,
                part: row.integer(1)?,
                language: row.integer(2)?,
                key: row.text(3)?.to_owned(),
            })
        });
        Ok((candidates, last))
    }
}

/// Where a read of a range ended: the primary key of its last row, without
/// the columns of the generation and kind that the range fixes.
struct RangePosition {
    key: String,
    part: i64,
    entry_id: i64,
    language: i64,
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
