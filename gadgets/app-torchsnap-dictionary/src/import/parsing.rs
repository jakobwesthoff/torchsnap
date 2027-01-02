// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Lines into rows
// =========================================================

use serde::{Deserialize, Serialize};

use super::{ImportError, Pending};
use crate::input::parser::{Header, LineError, ParsedLine, collapse_whitespace, parse_line};
use crate::input::rows::{inner_words, terms_of};
use crate::sql::SqlValue;

/// The share of malformed lines from which the import refuses the file.
const MALFORMED_PERCENT: u64 = 1;

/// The rows an import has written so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Counts {
    /// Entry lines parsed: the headwords of the status.
    pub lines: u64,
    /// Parts of one side over all lines: the entries of the status.
    pub parts: u64,
    pub malformed: u64,
}

/// What the lines read so far add up to. It is part of a job's checkpoint,
/// so a resumed import goes on with the same numbers and the same entry ids.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Parsing {
    pub header: Header,
    pub counts: Counts,
    pub first_malformed: Option<String>,
    /// How many lines of the text are used up, comments and blanks included.
    pub line_number: u64,
    pub next_entry_id: i64,
}

impl Parsing {
    /// Takes the next line of the text. A comment line feeds the header, a
    /// blank line nothing, and an entry line its rows into `pending`. A line
    /// that is no entry is counted, and the first one is remembered.
    pub fn take_line(&mut self, line: Result<String, ()>, pending: &mut Pending) {
        self.line_number += 1;
        let line = match line {
            Ok(line) => line,
            Err(()) => {
                self.count_malformed("a line that is not valid UTF-8");
                return;
            }
        };
        if line.trim().is_empty() || self.header.absorb(&line) {
            return;
        }
        match parse_line(&line) {
            Ok(parsed) => self.add_rows(&line, &parsed, pending),
            Err(error) => self.count_malformed(&describe(self.line_number, error)),
        }
    }

    fn count_malformed(&mut self, reason: &str) {
        self.counts.malformed += 1;
        let line = self.line_number;
        self.first_malformed
            .get_or_insert_with(|| format!("line {line}: {reason}"));
    }

    fn add_rows(&mut self, line: &str, parsed: &ParsedLine, pending: &mut Pending) {
        let id = self.next_entry_id;
        self.next_entry_id += 1;
        self.counts.lines += 1;
        self.counts.parts += parsed.part_count() as u64;

        let (german, english) = line
            .split_once(" :: ")
            .expect("a parsed line has its separator");
        pending.entries.push(vec![
            SqlValue::Integer(id),
            SqlValue::Integer(self.line_number as i64),
            SqlValue::Text(collapse_whitespace(german)),
            SqlValue::Text(collapse_whitespace(english)),
        ]);
        for term in terms_of(parsed) {
            let kind = SqlValue::Integer(i64::from(term.kind()));
            let part = SqlValue::Integer(term.part as i64);
            let language = SqlValue::Integer(term.language as i64);
            for (position, word) in inner_words(&term.key) {
                pending.words.push(vec![
                    kind.clone(),
                    SqlValue::Text(word.to_owned()),
                    part.clone(),
                    SqlValue::Integer(id),
                    language.clone(),
                    SqlValue::Integer(position as i64),
                ]);
            }
            pending.terms.push(vec![
                kind,
                SqlValue::Text(term.key),
                part,
                SqlValue::Integer(id),
                language,
                SqlValue::Integer(term.synonym as i64),
                SqlValue::Integer(term.synonyms as i64),
                SqlValue::Integer(term.flags),
            ]);
        }
    }

    /// The rule that decides whether the text read is a whole Ding word
    /// list, before anything of it goes live.
    pub fn accept(&self) -> Result<(), ImportError> {
        if self.header.version.is_none() || self.header.license.is_none() {
            return Err(ImportError::NotAWordList(
                "its header lines Version and License are missing".to_owned(),
            ));
        }
        if self.counts.lines == 0 {
            return Err(ImportError::NotAWordList("it has no entries".to_owned()));
        }
        let total = self.counts.lines + self.counts.malformed;
        if self.counts.malformed * 100 >= total * MALFORMED_PERCENT {
            return Err(ImportError::TooManyMalformed {
                malformed: self.counts.malformed,
                total,
                first: self.first_malformed.clone().unwrap_or_default(),
            });
        }
        if let Some(stats) = self.header.stats {
            if self.counts.lines != stats.main {
                return Err(ImportError::Incomplete(format!(
                    "the header promises {} entries and the file holds {}",
                    stats.main, self.counts.lines
                )));
            }
            if self.counts.parts != stats.entries {
                return Err(ImportError::Incomplete(format!(
                    "the header promises {} translations and the file holds {}",
                    stats.entries, self.counts.parts
                )));
            }
        }
        Ok(())
    }
}

fn describe(line: u64, error: LineError) -> String {
    format!("line {line}: {error}")
}
