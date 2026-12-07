// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The search over the imported tables: a first cut of the classes of the
//! plan, enough to measure their latency on the real word list.
//!
//! The query is folded like a stored key. A hit is an entry's part, found
//! by the class that matched first, and the classes run one after another
//! until the limit is reached, so a query with many exact hits never pays
//! for the prefix ranges behind them:
//!
//! 1. the key of a headword (the first part of a line) equals the query
//! 2. the key of a later part equals the query
//! 3. a headword key starts with the query
//! 4. a later part's key starts with the query
//! 5. a word inside a headword key starts with the query
//! 6. a word inside a later part's key starts with the query
//!
//! A query that spells an umlaut as `ae`, `oe` or `ue` runs the classes a
//! second time with the plain letter, below the direct hits.
//!
//! Every read filters on the active generation, which one query reads
//! before the first class.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::fold::fold;
use crate::sql::{Sql, SqlError, SqlValue, meta_get};

/// The most hits a search returns.
pub const MAX_HITS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    ExactHead,
    ExactLater,
    PrefixHead,
    PrefixLater,
    InnerWordHead,
    InnerWordLater,
}

const CLASSES: [Class; 6] = [
    Class::ExactHead,
    Class::ExactLater,
    Class::PrefixHead,
    Class::PrefixLater,
    Class::InnerWordHead,
    Class::InnerWordLater,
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
fn umlaut_variant(key: &str) -> Option<String> {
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

/// The hits for `query`, at most `limit`. Empty when no dictionary is
/// installed or the query has nothing to look up.
pub fn search(db: &impl Sql, query: &str, limit: usize) -> Result<SearchResult, SqlError> {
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
        seen: HashSet::new(),
        hits: Vec::new(),
    };
    let mut keys = vec![(folded.key.clone(), false)];
    if let Some(variant) = umlaut_variant(&folded.key) {
        keys.push((variant, true));
    }
    for (key, variant) in keys {
        for class in CLASSES {
            if lookup.hits.len() >= limit {
                break;
            }
            let started = Instant::now();
            let rows = lookup.run_class(class, &key, variant)?;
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
struct Lookup<'a, D: Sql> {
    db: &'a D,
    generation: i64,
    limit: usize,
    /// The parts that are hits already, so a later class skips them.
    seen: HashSet<(i64, i64)>,
    hits: Vec<Hit>,
}

impl<D: Sql> Lookup<'_, D> {
    /// Runs one class and adds its new hits. Returns the rows it read.
    fn run_class(&mut self, class: Class, key: &str, variant: bool) -> Result<usize, SqlError> {
        let head = i64::from(matches!(
            class,
            Class::ExactHead | Class::PrefixHead | Class::InnerWordHead
        ));
        let table = match class {
            Class::InnerWordHead | Class::InnerWordLater => "word",
            _ => "term",
        };
        let exact = matches!(class, Class::ExactHead | Class::ExactLater);
        let order = if exact && table == "term" {
            " ORDER BY synonym, entry_id"
        } else {
            ""
        };
        // Two hits of one part on both sides are one hit, so a few more rows
        // than the room are read.
        let room = self.limit - self.hits.len();
        let rows_wanted = (room * 2) as i64;
        let mut params = vec![SqlValue::Integer(self.generation), SqlValue::Integer(head)];
        let condition = if exact {
            params.push(SqlValue::Text(key.to_owned()));
            "key = ?".to_owned()
        } else {
            // A prefix that is not the last of its kind has an upper bound; the
            // exact match of the key is class 1 or 2.
            params.push(SqlValue::Text(key.to_owned()));
            match prefix_upper_bound(key) {
                Some(bound) => {
                    params.push(SqlValue::Text(bound));
                    if table == "term" {
                        "key > ? AND key < ?".to_owned()
                    } else {
                        "key >= ? AND key < ?".to_owned()
                    }
                }
                None => {
                    if table == "term" {
                        "key > ?".to_owned()
                    } else {
                        "key >= ?".to_owned()
                    }
                }
            }
        };
        params.push(SqlValue::Integer(rows_wanted));
        let sql = format!(
            "SELECT entry_id, part, lang FROM {table} WHERE gen = ? AND head = ? AND {condition}{order} LIMIT ?"
        );
        let rows = self.db.query(&sql, &params)?;
        let count = rows.len();
        for row in rows {
            let (SqlValue::Integer(entry_id), SqlValue::Integer(part), SqlValue::Integer(language)) =
                (&row[0], &row[1], &row[2])
            else {
                continue;
            };
            if self.hits.len() >= self.limit {
                break;
            }
            if self.seen.insert((*entry_id, *part)) {
                self.hits.push(Hit {
                    entry_id: *entry_id,
                    part: *part,
                    language: *language,
                    class,
                    variant,
                });
            }
        }
        Ok(count)
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
