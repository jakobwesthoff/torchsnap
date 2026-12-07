// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an import of a word list is made of, apart from the job that runs
//! it (`import_job.rs`): turning lines into rows, writing the rows, the rule
//! that accepts a text, and the generations of the data.
//!
//! # Generations
//!
//! An import writes under the generation after the active one, while
//! `meta.active_gen` keeps pointing at the data the gadget answers from.
//! The switch is one short transaction on `meta`. Rows of a generation that
//! is not active are leftovers of an interrupted import or the old data
//! after a switch, and [`clean_up`] removes them in chunks that each fit a
//! step of the job.

use serde::{Deserialize, Serialize};

use crate::parser::{Header, LineError, ParsedLine, collapse_whitespace, parse_line};
use crate::rows::{inner_words, terms_of};
use crate::sql::{Sql, SqlError, SqlValue};

// =========================================================
// Tunables
// =========================================================

/// How many term rows wait before the batch is written. A batch is the
/// unit of work of a step, which checks its budget after each. Each
/// `execute_batch` call has a fixed cost, so smaller batches slow the
/// import down while the longest step stays the same.
pub const BATCH_TERM_ROWS: usize = 2000;

/// How many rows one delete of a clean-up chunk removes at most.
pub const CLEAN_UP_ROWS: i64 = 5000;

/// The share of malformed lines from which the import refuses the file.
const MALFORMED_PERCENT: u64 = 1;

// Keys of the `meta` table.
pub const META_ACTIVE_GEN: &str = "active_gen";
pub const META_VERSION: &str = "source_version";
pub const META_LICENSE: &str = "license";
pub const META_ENTRIES: &str = "entries";
pub const META_HEADWORDS: &str = "headwords";
pub const META_FILE_NAME: &str = "file_name";
pub const META_FILE_SIZE: &str = "file_size";
pub const META_IMPORTED_AT: &str = "imported_at";
pub const META_FAILURE: &str = "last_failure";

// =========================================================
// Errors
// =========================================================

/// Why an import ended without data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The text is not a Ding word list.
    NotAWordList(String),
    /// The text is a word list that stops before its end.
    Incomplete(String),
    /// Too many lines are not entries.
    TooManyMalformed {
        malformed: u64,
        total: u64,
        first: String,
    },
    /// The bytes could not be read.
    Read(String),
    /// The text the import was to read is no longer there: the gadget
    /// stopped meanwhile. The message tells the user what to do.
    SourceGone(String),
    /// The database has no room left.
    Full,
    /// The database refused a statement.
    Database(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAWordList(why) => write!(f, "This is not a Ding word list: {why}"),
            Self::Incomplete(why) => write!(f, "The word list is incomplete: {why}"),
            Self::TooManyMalformed {
                malformed,
                total,
                first,
            } => write!(
                f,
                "{malformed} of {total} lines are no entries, so this is not a Ding word list. The first: {first}"
            ),
            Self::Read(why) => write!(f, "The word list could not be read: {why}"),
            Self::SourceGone(message) => f.write_str(message),
            Self::Full => write!(f, "The dictionary store is full"),
            Self::Database(why) => write!(f, "The dictionary store refused a statement: {why}"),
        }
    }
}

impl From<SqlError> for ImportError {
    fn from(error: SqlError) -> Self {
        match error {
            SqlError::Full => Self::Full,
            other => Self::Database(other.to_string()),
        }
    }
}

impl From<torchsnap_gadget_sdk::sql_storage::BatchError> for ImportError {
    fn from(failure: torchsnap_gadget_sdk::sql_storage::BatchError) -> Self {
        failure.error.into()
    }
}

// =========================================================
// Lines into rows
// =========================================================

/// What the file was, for the record in `meta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub name: String,
    pub size: u64,
    /// Unix seconds.
    pub imported_at: i64,
}

/// The rows an import has written so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Counts {
    /// Entry lines parsed: the headwords of the status.
    pub lines: u64,
    /// Parts of one side over all lines: the entries of the status.
    pub parts: u64,
    pub terms: u64,
    pub words: u64,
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

/// The rows of parsed lines that wait for their statement. A statement is
/// prepared once and runs for all the rows of a table.
#[derive(Default)]
pub struct Pending {
    entries: Vec<Vec<SqlValue>>,
    terms: Vec<Vec<SqlValue>>,
    words: Vec<Vec<SqlValue>>,
}

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.terms.is_empty() && self.words.is_empty()
    }

    pub fn term_rows(&self) -> usize {
        self.terms.len()
    }

    /// The rows by table, for a test that writes them one at a time.
    #[cfg(test)]
    pub fn tables(&mut self) -> [&mut Vec<Vec<SqlValue>>; 3] {
        [&mut self.entries, &mut self.terms, &mut self.words]
    }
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
            let kind = SqlValue::Integer(term.kind());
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
                self.counts.words += 1;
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
            self.counts.terms += 1;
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

// =========================================================
// Writing rows
// =========================================================

/// The statements that write the rows of one generation. The generation is
/// part of the text, so no row carries it as a parameter, and each
/// statement is prepared once for all the rows of a batch.
pub struct Statements {
    entry: String,
    term: String,
    word: String,
}

impl Statements {
    pub fn new(generation: i64) -> Self {
        Self {
            entry: format!(
                "INSERT INTO entry (id, gen, line, de, en) VALUES (?, {generation}, ?, ?, ?)"
            ),
            // OR IGNORE: a line's terms are made unique before they get
            // here, so this only guards against a duplicate that would
            // otherwise fail an hour-long import at its last line.
            term: format!(
                "INSERT OR IGNORE INTO term (gen, kind, key, part, entry_id, lang, synonym, synonyms, flags) VALUES ({generation}, ?, ?, ?, ?, ?, ?, ?, ?)"
            ),
            word: format!(
                "INSERT OR IGNORE INTO word (gen, kind, key, part, entry_id, lang, position) VALUES ({generation}, ?, ?, ?, ?, ?, ?)"
            ),
        }
    }

    /// The three statements, for a test that writes rows one at a time.
    #[cfg(test)]
    pub fn sql(&self) -> [&str; 3] {
        [&self.entry, &self.term, &self.word]
    }

    /// Writes the waiting rows, entries first, and empties `pending`.
    pub fn write(
        &self,
        tx: &torchsnap_gadget_sdk::jobs::Tx<'_>,
        pending: &mut Pending,
    ) -> Result<(), ImportError> {
        for (sql, rows) in [
            (&self.entry, &mut pending.entries),
            (&self.term, &mut pending.terms),
            (&self.word, &mut pending.words),
        ] {
            if !rows.is_empty() {
                tx.execute_batch(sql, rows)?;
                rows.clear();
            }
        }
        Ok(())
    }
}

// =========================================================
// Clean-up of generations
// =========================================================

/// Which rows are leftovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leftovers {
    /// Every generation after this one: the rows of an import that did not
    /// finish.
    Above(i64),
    /// Every generation before this one: the old data after a switch.
    Below(i64),
}

/// Removes one chunk of leftover rows, at most [`CLEAN_UP_ROWS`] from one
/// table, and returns how many it removed. Zero means nothing is left.
///
/// The tables with a composite key delete by the key as a row value, which
/// SQLite answers from the primary key without a scan, and the bundled
/// SQLite has no `DELETE ... LIMIT`.
pub fn clean_up(db: &impl Sql, which: Leftovers) -> Result<u64, SqlError> {
    let (comparison, bound) = match which {
        Leftovers::Above(generation) => (">", generation),
        Leftovers::Below(generation) => ("<", generation),
    };
    let statements = [
        format!(
            "DELETE FROM word WHERE (gen, kind, key, part, entry_id, lang, position) IN \
             (SELECT gen, kind, key, part, entry_id, lang, position FROM word \
              WHERE gen {comparison} ? LIMIT {CLEAN_UP_ROWS})"
        ),
        format!(
            "DELETE FROM term WHERE (gen, kind, key, part, entry_id, lang) IN \
             (SELECT gen, kind, key, part, entry_id, lang FROM term \
              WHERE gen {comparison} ? LIMIT {CLEAN_UP_ROWS})"
        ),
        format!(
            "DELETE FROM entry WHERE id IN \
             (SELECT id FROM entry WHERE gen {comparison} ? LIMIT {CLEAN_UP_ROWS})"
        ),
    ];
    // Words and terms go before their entries, so a reader that still
    // looks at the generation finds no term without its entry.
    for sql in &statements {
        let removed = db.execute(sql, &[SqlValue::Integer(bound)])?;
        if removed > 0 {
            return Ok(removed);
        }
    }
    Ok(0)
}

/// Makes the dictionary uninstalled: nothing is live from this statement
/// on. The rows stay until [`clean_up`] removes them chunk by chunk, so
/// no reader sees a half-removed generation.
pub fn deactivate(db: &impl Sql) -> Result<(), SqlError> {
    db.execute("DELETE FROM meta", &[]).map(drop)
}

/// The reason of the last failed import, if one is recorded.
pub fn last_failure(db: &impl Sql) -> Result<Option<String>, SqlError> {
    crate::sql::meta_get(db, META_FAILURE)
}
