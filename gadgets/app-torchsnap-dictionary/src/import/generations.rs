// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use super::{CLEAN_UP_ROWS, ImportError, Pending};
use crate::sql::{SqlError, SqlValue};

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
        tx: &torchsnap_gadget_sdk::sql_storage::Transaction<'_>,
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
pub fn clean_up(db: &SqlHandle, which: Leftovers) -> Result<u64, SqlError> {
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
pub fn deactivate(db: &SqlHandle) -> Result<(), SqlError> {
    db.execute("DELETE FROM meta", &[]).map(drop)
}
