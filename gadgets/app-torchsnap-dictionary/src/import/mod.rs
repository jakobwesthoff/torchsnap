// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an import of a word list is made of, apart from the job that runs
//! it (`import_job.rs`): turning lines into rows and the rule that accepts a
//! text (`parsing.rs`), writing the rows and the generations of the data
//! (`generations.rs`).
//!
//! # Generations
//!
//! An import writes under the generation after the active one, while
//! `meta.active_gen` keeps pointing at the data the gadget answers from.
//! The switch is one short transaction on `meta`. Rows of a generation that
//! is not active are leftovers of an interrupted import or the old data
//! after a switch, and [`clean_up`] removes them in chunks that each fit a
//! step of the job.

mod generations;
pub mod import_job;
mod parsing;
pub mod status;
pub mod tasks;

use serde::{Deserialize, Serialize};

use crate::sql::{SqlError, SqlValue};

pub use generations::{Leftovers, Statements, clean_up, deactivate};
pub use parsing::{Counts, Parsing};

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
            SqlError::Full(_) => Self::Full,
            other => Self::Database(other.to_string()),
        }
    }
}

impl From<torchsnap_gadget_sdk::sql_storage::BatchError> for ImportError {
    fn from(failure: torchsnap_gadget_sdk::sql_storage::BatchError) -> Self {
        failure.error.into()
    }
}

/// What the file was, for the record in `meta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub name: String,
    pub size: u64,
    /// Unix seconds.
    pub imported_at: i64,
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
