// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The full-text search over the history: its two FTS5 indexes, which the
//! migration declares. Both use an entry's `seq` as their rowid.

use torchsnap_gadget_sdk::sql_storage::{SqlError, SqlHandle, SqlValue, Transaction};
use torchsnap_gadget_sdk::warn;

use crate::history::failed;
use crate::search::{MatchTerms, match_terms};

const INDEXES: [&str; 2] = ["clipboard_words", "clipboard_fragments"];

/// The most entries a list or a search returns. The host refuses a list higher
/// than `MAX_COLLECTION_POINTS`, and this many compact rows stay below it.
const MAX_KEYS: i64 = 1 << 18;

/// The search for long and short terms together.
///
/// The `+` keeps SQLite from handing the hits of the word index to the
/// trigram index, which would then run its match once for each of them: tens
/// of seconds in a large history.
const BOTH_KINDS: &str = "SELECT rowid FROM clipboard_fragments WHERE clipboard_fragments MATCH ?
     AND +rowid IN (SELECT rowid FROM clipboard_words WHERE clipboard_words MATCH ?)
     ORDER BY rowid DESC LIMIT ?";

/// Every entry, newest first.
const ALL_SEQS: &str = "SELECT seq FROM clipboard_entries ORDER BY seq DESC LIMIT ?";

// =========================================================
// Searching
// =========================================================

/// The `seq` of each entry `query` finds, newest first. Both indexes use
/// `seq` as their rowid, so ordering by rowid is ordering by time. A query
/// without a letter or digit finds every entry.
pub fn matching_seqs(db: &SqlHandle, query: &str) -> Result<Vec<i64>, String> {
    let MatchTerms { fragments, words } = match_terms(query);
    let searching = fragments.is_some() || words.is_some();
    let operation = if searching {
        "select the history entries matching the search"
    } else {
        "select the history entries"
    };

    let (sql, mut params) = match (fragments, words) {
        (None, None) => (ALL_SEQS, vec![]),
        (Some(fragments), None) => (
            "SELECT rowid FROM clipboard_fragments WHERE clipboard_fragments MATCH ?
             ORDER BY rowid DESC LIMIT ?",
            vec![SqlValue::from(fragments)],
        ),
        (None, Some(words)) => (
            "SELECT rowid FROM clipboard_words WHERE clipboard_words MATCH ?
             ORDER BY rowid DESC LIMIT ?",
            vec![SqlValue::from(words)],
        ),
        (Some(fragments), Some(words)) => (
            BOTH_KINDS,
            vec![SqlValue::from(fragments), SqlValue::from(words)],
        ),
    };
    params.push(SqlValue::from(MAX_KEYS));

    Ok(db
        .query(sql, &params)
        .map_err(failed(operation))?
        .iter()
        .filter_map(|row| row.integer(0))
        .collect())
}

// =========================================================
// Deleting and merging
// =========================================================

/// Runs `change` in a transaction with FTS5's `secure-delete` on for both
/// indexes, so that the text the change takes out of them does not stay in
/// the database file.
///
/// The setting makes every delete slow, so it is off again afterwards.
pub fn overwriting<T>(
    db: &SqlHandle,
    change: impl FnOnce(&Transaction) -> Result<T, SqlError>,
) -> Result<T, SqlError> {
    let changed = db.transaction(|transaction| {
        set_overwriting(transaction, true)?;
        let value = change(transaction)?;
        set_overwriting(transaction, false)?;
        Ok(value)
    });
    // The rollback restores the stored setting, but the open index keeps it
    // on until it is set again.
    if changed.is_err()
        && let Err(error) = set_overwriting(db, false)
    {
        warn!(
            reason = error.to_string(); "Could not turn off secure-delete for the search index, so deleting stays slow: {error}"
        );
    }
    changed
}

fn set_overwriting(db: &SqlHandle, on: bool) -> Result<(), SqlError> {
    for index in INDEXES {
        db.execute(
            &format!("INSERT INTO {index} ({index}, rank) VALUES ('secure-delete', ?1)"),
            &[SqlValue::from(i64::from(on))],
        )?;
    }
    Ok(())
}

/// Merges each index into one part, which drops the text of deleted entries.
pub fn optimize(db: &SqlHandle) -> Result<(), String> {
    run_on_each(db, "optimize", "optimize the search index")
}

/// Empties both indexes and fills them again with the entries there are.
pub fn rebuild(db: &SqlHandle) -> Result<(), String> {
    run_on_each(db, "rebuild", "rebuild the search index")
}

/// Runs the FTS5 command `command` on both indexes.
fn run_on_each(db: &SqlHandle, command: &str, operation: &str) -> Result<(), String> {
    for index in INDEXES {
        db.execute(
            &format!("INSERT INTO {index} ({index}) VALUES ('{command}')"),
            &[],
        )
        .map_err(failed(operation))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
