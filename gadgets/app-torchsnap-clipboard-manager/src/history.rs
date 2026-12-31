// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every statement on the history's database. The migration explains the
//! tables and the order of the entries.
//!
//! An entry and its blobs always change in the same transaction, so a
//! failure leaves neither a row without its content nor a blob without its
//! row.
//!
//! An error is a message that starts with what was being done.

use std::collections::HashMap;
use std::fmt::Display;

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::sql_storage::{
    BeginMode, Row, SqlError, SqlHandle, SqlValue, Transaction,
};
use torchsnap_gadget_sdk::warn;

use crate::describe::{Description, format_label};
use crate::search::{MatchTerms, match_terms};

const INDEXES: [&str; 2] = ["clipboard_words", "clipboard_fragments"];

/// The most entries a list or a search returns, which keeps its keys within
/// the largest result a statement may have.
const MAX_KEYS: i64 = 200_000;

/// The most entries one call of [`delete_oldest`] deletes for the storage
/// time and for "Clear history", which keeps their blob keys within the
/// largest result a statement may have.
pub const ENTRIES_PER_PART: i64 = 1_000;

/// The search for long and short terms together.
///
/// The `+` keeps SQLite from handing the hits of the word index to the
/// trigram index, which would then run its match once for each of them: tens
/// of seconds in a large history.
const BOTH_KINDS: &str = "SELECT rowid FROM clipboard_fragments WHERE clipboard_fragments MATCH ?
     AND +rowid IN (SELECT rowid FROM clipboard_words WHERE clipboard_words MATCH ?)
     ORDER BY rowid DESC LIMIT ?";

/// The `seq` of an entry that moves to the front.
const FRONT_SEQ: &str = "(SELECT MAX(seq) + 1 FROM clipboard_entries)";

/// Whether the entry `?1` stands behind another one. No row when the history
/// holds no such entry.
const IS_BEHIND: &str = "SELECT seq < (SELECT MAX(seq) FROM clipboard_entries)
     FROM clipboard_entries WHERE id = ?1";

/// Every entry, newest first.
const ALL_SEQS: &str = "SELECT seq FROM clipboard_entries ORDER BY seq DESC LIMIT ?";

/// The number of entries of each primary format.
const FORMAT_COUNTS: &str =
    "SELECT primary_format, COUNT(*) FROM clipboard_entries GROUP BY primary_format";

/// The entries [`delete_oldest`] picks: at most `?2` of those copied before
/// `?1`, the oldest first.
const OLDEST: &str = "SELECT id FROM clipboard_entries WHERE copied_at < ?1
     ORDER BY copied_at, seq LIMIT ?2";

/// An entry that is not stored yet.
pub struct NewEntry<'a> {
    pub id: &'a str,
    pub copied_at: i64,
    pub source_app: Option<&'a str>,
    pub description: &'a Description,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub copied_at: i64,
    pub primary_format: ClipFormat,
    /// Each stored format with the size of its content.
    pub formats: Vec<(ClipFormat, u64)>,
}

/// What a row of the list shows of an entry. The list finds it again by its
/// `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedEntry {
    pub id: String,
    pub copied_at: i64,
    pub primary_format: ClipFormat,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statistics {
    pub total_entries: u64,
    pub entries_by_format: HashMap<ClipFormat, u64>,
    pub total_size_bytes: u64,
}

/// The name the database has for a format, in its rows and in the keys of
/// its blobs.
pub fn format_name(format: ClipFormat) -> &'static str {
    match format {
        ClipFormat::Text => "text",
        ClipFormat::Files => "files",
        ClipFormat::Html => "html",
        ClipFormat::Rtf => "rtf",
        ClipFormat::Image => "image",
    }
}

/// The format with this name in the database, the reverse of [`format_name`].
pub fn format_from_name(name: &str) -> Option<ClipFormat> {
    [
        ClipFormat::Text,
        ClipFormat::Files,
        ClipFormat::Html,
        ClipFormat::Rtf,
        ClipFormat::Image,
    ]
    .into_iter()
    .find(|&format| format_name(format) == name)
}

pub fn blob_key(id: &str, format: ClipFormat) -> String {
    format!("{id}/{}", format_name(format))
}

// =========================================================
// Storing and moving
// =========================================================

/// Moves the entry `id` to the front as a copy made now by `source_app`.
/// `false` when the history holds no such entry.
pub fn copied_again(
    db: &SqlHandle,
    id: &str,
    now: i64,
    source_app: Option<&str>,
) -> Result<bool, String> {
    move_to_front(
        db,
        "copied_at = ?2, source_app = ?3",
        &[
            SqlValue::from(id),
            SqlValue::from(now),
            optional(source_app),
        ],
        "look up an entry with the same content",
        "move the entry with the same content to the front",
    )
}

/// Moves the entry `id` to the front, as a paste does.
pub fn bring_to_front(db: &SqlHandle, id: &str, now: i64) -> Result<(), String> {
    const BUMP: &str = "bump the timestamp of the entry";

    move_to_front(
        db,
        "copied_at = ?2",
        &[SqlValue::from(id), SqlValue::from(now)],
        BUMP,
        BUMP,
    )
    .map(drop)
}

/// Sets the columns `set` of an entry and moves it to the front. `values`
/// starts with the entry's id, which is `?1`. `false` when the history holds
/// no such entry. `look_up` and `write` say in an error what was being done.
///
/// An entry that is at the front already keeps its `seq`. Nothing leaves the
/// indexes then, so they are not switched to overwriting.
fn move_to_front(
    db: &SqlHandle,
    set: &str,
    values: &[SqlValue],
    look_up: &str,
    write: &str,
) -> Result<bool, String> {
    let Some(found) = db
        .query_one(IS_BEHIND, &values[..1])
        .map_err(failed(look_up))?
    else {
        return Ok(false);
    };
    let written = if found.integer(0) == Some(1) {
        overwriting(db, |transaction| {
            transaction.execute(
                &format!("UPDATE clipboard_entries SET seq = {FRONT_SEQ}, {set} WHERE id = ?1"),
                values,
            )
        })
    } else {
        db.execute(
            &format!("UPDATE clipboard_entries SET {set} WHERE id = ?1"),
            values,
        )
    };
    written.map_err(failed(write))?;
    Ok(true)
}

/// Stores `entry` with its contents. In a full database the oldest entries
/// make room, and they stay when the new one does not fit after all.
pub fn insert(db: &SqlHandle, entry: &NewEntry, contents: &[ClipItem]) -> Result<(), String> {
    const ENTRY: &str = "insert the entry";
    let content_of = |format: ClipFormat| {
        failed(format!(
            "insert the content of the {} format",
            format_name(format)
        ))
    };

    let transaction = db.begin(BeginMode::Immediate).map_err(failed(ENTRY))?;

    // The blobs go in first. The host refuses a blob that would use the last
    // free part of the database, so the rows and the index still fit after.
    // That holds at the 4 GiB of the manifest. A much smaller bound would
    // need more room for the index than is kept free.
    for item in contents {
        let key = blob_key(entry.id, item.format());
        while let Err(error) = transaction.put_blob(&key, item.content()) {
            if !matches!(error, SqlError::Full(_)) {
                return Err(content_of(item.format())(error));
            }
            match delete_oldest(&transaction, i64::MAX, 1) {
                Ok(0) => return Err(content_of(item.format())(error)),
                Ok(_) => {}
                // On a full disk SQLite has rolled the transaction back, and
                // the host then refuses the delete. The first error names the
                // cause.
                Err(refused) => {
                    return Err(format!(
                        "{}; {}",
                        content_of(item.format())(error),
                        failed("delete the oldest entry")(refused)
                    ));
                }
            }
        }
    }

    transaction
        .execute(
            "INSERT INTO clipboard_entries
                 (id, copied_at, primary_format, title, index_text, source_app)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            &[
                SqlValue::from(entry.id),
                SqlValue::from(entry.copied_at),
                SqlValue::from(format_name(entry.description.primary_format)),
                SqlValue::from(entry.description.title.as_str()),
                SqlValue::from(entry.description.index_text.as_str()),
                optional(entry.source_app),
            ],
        )
        .map_err(failed(ENTRY))?;

    for item in contents {
        transaction
            .execute(
                "INSERT INTO clipboard_content (entry_id, format, size_bytes)
                 VALUES (?1, ?2, ?3)",
                &[
                    SqlValue::from(entry.id),
                    SqlValue::from(format_name(item.format())),
                    SqlValue::from(integer(item.content().size_bytes())),
                ],
            )
            .map_err(content_of(item.format()))?;
    }

    transaction.commit().map_err(failed(ENTRY))
}

/// The content of one format of the entry `id`, `None` without it.
pub fn stored_content(
    db: &SqlHandle,
    id: &str,
    format: ClipFormat,
) -> Result<Option<Blob>, String> {
    db.open_blob(&blob_key(id, format)).map_err(failed(format!(
        "open the content of the {} format",
        format_name(format)
    )))
}

/// Every stored format of the entry `id`, as it goes to the clipboard again.
pub fn stored_contents(db: &SqlHandle, id: &str) -> Result<Vec<ClipItem>, String> {
    let entry = entry(db, id)?.ok_or("the history no longer holds it")?;
    entry
        .formats
        .into_iter()
        .map(|(format, _)| {
            let content = stored_content(db, id, format)?
                .ok_or_else(|| format!("its {} content is gone", format_label(format)))?;
            Ok(ClipItem::new(format, content))
        })
        .collect()
}

// =========================================================
// Deleting
// =========================================================

/// Deletes the entry `id` and overwrites it in the database file.
pub fn remove(db: &SqlHandle, id: &str) -> Result<(), String> {
    overwriting(db, |transaction| {
        delete_blobs(
            transaction,
            "SELECT entry_id, format FROM clipboard_content WHERE entry_id = ?1",
            &[SqlValue::from(id)],
        )?;
        transaction.execute(
            "DELETE FROM clipboard_entries WHERE id = ?1",
            &[SqlValue::from(id)],
        )
    })
    .map(drop)
    .map_err(failed("delete the clipboard entry"))
}

/// Deletes at most `part` of the entries copied more than `days` before
/// `now`, the oldest first, and returns how many it deleted. As many as
/// `part` means that more may be left. Zero days count as one, as they would
/// delete the whole history.
///
/// The part has its own transaction, so it stays deleted when a later call
/// runs out of time.
pub fn delete_expired_part(db: &SqlHandle, days: u64, now: i64, part: i64) -> Result<u64, String> {
    const SECONDS_PER_DAY: u64 = 86_400;
    let kept = integer(days.max(1).saturating_mul(SECONDS_PER_DAY));
    let before = now.saturating_sub(kept);

    in_transaction(db, |transaction| delete_oldest(transaction, before, part))
        .map_err(failed("delete the expired entries"))
}

/// Deletes every entry.
///
/// The delete trigger would take each entry's text out of the indexes one
/// by one, which is slow and leaves the text in them. The trigger is dropped
/// for this transaction, and FTS5 empties the indexes as a whole.
pub fn clear(db: &SqlHandle) -> Result<(), String> {
    clear_in_parts(db, ENTRIES_PER_PART)
}

fn clear_in_parts(db: &SqlHandle, part: i64) -> Result<(), String> {
    in_transaction(db, |transaction| {
        // The migration is the trigger's only home, so its text is read back.
        let trigger = transaction
            .query_one(
                "SELECT sql FROM sqlite_schema
                 WHERE type = 'trigger' AND name = 'clipboard_entries_delete'",
                &[],
            )?
            .and_then(|row| row.text(0).map(str::to_owned))
            .ok_or_else(|| SqlError::Other("the delete trigger is missing".to_owned()))?;
        transaction.execute("DROP TRIGGER clipboard_entries_delete", &[])?;
        for index in INDEXES {
            transaction.execute(
                &format!("INSERT INTO {index} ({index}) VALUES ('delete-all')"),
                &[],
            )?;
        }

        while delete_oldest(transaction, i64::MAX, part)? > 0 {}
        transaction.execute(&trigger, &[])
    })
    .map(drop)
    .map_err(failed("clear the clipboard history"))
}

/// Deletes the blobs of the contents `select` returns as `(entry_id, format)`
/// rows.
fn delete_blobs(
    transaction: &Transaction,
    select: &str,
    params: &[SqlValue],
) -> Result<(), SqlError> {
    for row in transaction.query(select, params)? {
        let key = blob_key(&column_text(&row, 0), column_format(&row, 1));
        transaction.delete_blob(&key)?;
    }
    Ok(())
}

/// Deletes at most `limit` of the entries copied before `before`, the oldest
/// first, and returns how many went.
fn delete_oldest(transaction: &Transaction, before: i64, limit: i64) -> Result<u64, SqlError> {
    let params = [SqlValue::from(before), SqlValue::from(limit)];
    // The blobs go first: FTS5 writes a deletion as new entries, which in a
    // full database need the pages the blobs free.
    delete_blobs(
        transaction,
        &format!("SELECT entry_id, format FROM clipboard_content WHERE entry_id IN ({OLDEST})"),
        &params,
    )?;
    transaction.execute(
        &format!("DELETE FROM clipboard_entries WHERE id IN ({OLDEST})"),
        &params,
    )
}

// =========================================================
// Reading
// =========================================================

pub fn entry(db: &SqlHandle, id: &str) -> Result<Option<Entry>, String> {
    let found = db
        .query_one(
            "SELECT copied_at, primary_format
             FROM clipboard_entries WHERE id = ?1",
            &[SqlValue::from(id)],
        )
        .map_err(failed("load the clipboard entry"))?;
    let Some(row) = found else {
        return Ok(None);
    };
    let formats = db
        .query(
            "SELECT format, size_bytes FROM clipboard_content WHERE entry_id = ?1",
            &[SqlValue::from(id)],
        )
        .map_err(failed("load the formats of the entry"))?
        .iter()
        .map(|row| (column_format(row, 0), column_count(row, 1)))
        .collect();

    Ok(Some(Entry {
        id: id.to_owned(),
        copied_at: row.integer(0).unwrap_or_default(),
        primary_format: column_format(&row, 1),
        formats,
    }))
}

/// The entries of `seqs` that still exist, by their `seq`.
pub fn list_entries(db: &SqlHandle, seqs: &[i64]) -> Result<HashMap<i64, ListedEntry>, String> {
    let placeholders = vec!["?"; seqs.len()].join(", ");
    let params: Vec<SqlValue> = seqs.iter().copied().map(SqlValue::from).collect();
    Ok(db
        .query(
            &format!(
                "SELECT seq, id, copied_at, primary_format, title
                 FROM clipboard_entries WHERE seq IN ({placeholders})"
            ),
            &params,
        )
        .map_err(failed("load the entries of the list"))?
        .iter()
        .map(|row| {
            let entry = ListedEntry {
                id: column_text(row, 1),
                copied_at: row.integer(2).unwrap_or_default(),
                primary_format: column_format(row, 3),
                title: column_text(row, 4),
            };
            (row.integer(0).unwrap_or_default(), entry)
        })
        .collect())
}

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

pub fn statistics(db: &SqlHandle) -> Result<Statistics, String> {
    let entries_by_format: HashMap<ClipFormat, u64> = db
        .query(FORMAT_COUNTS, &[])
        .map_err(failed("count the entries per format"))?
        .iter()
        .map(|row| (column_format(row, 0), column_count(row, 1)))
        .collect();
    let total_size_bytes = db
        .query_one(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM clipboard_content",
            &[],
        )
        .map_err(failed("sum the size of the content"))?
        .map_or(0, |row| column_count(&row, 0));

    Ok(Statistics {
        total_entries: entries_by_format.values().sum(),
        entries_by_format,
        total_size_bytes,
    })
}

// =========================================================
// Cleaning up the file
// =========================================================

/// Merges each index into one part, which drops the text of deleted entries.
pub fn optimize(db: &SqlHandle) -> Result<(), String> {
    for index in INDEXES {
        db.execute(
            &format!("INSERT INTO {index} ({index}) VALUES ('optimize')"),
            &[],
        )
        .map_err(failed("optimize the search index"))?;
    }
    Ok(())
}

/// Gives the room of deleted entries back to the disk.
pub fn vacuum(db: &SqlHandle) -> Result<(), String> {
    db.vacuum().map_err(failed("vacuum the database"))
}

// =========================================================
// Transactions
// =========================================================

fn in_transaction<T>(
    db: &SqlHandle,
    work: impl FnOnce(&Transaction) -> Result<T, SqlError>,
) -> Result<T, SqlError> {
    let transaction = db.begin(BeginMode::Immediate)?;
    let value = work(&transaction)?;
    transaction.commit()?;
    Ok(value)
}

/// Runs `change` in a transaction with FTS5's `secure-delete` on for both
/// indexes, so that the text the change takes out of them does not stay in
/// the database file.
///
/// The setting makes every delete slow, so it is off again afterwards.
fn overwriting<T>(
    db: &SqlHandle,
    change: impl FnOnce(&Transaction) -> Result<T, SqlError>,
) -> Result<T, SqlError> {
    let changed = in_transaction(db, |transaction| {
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
            "could not turn off secure-delete for the search index, so deleting stays slow: {error}"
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

// =========================================================
// Values
// =========================================================

fn failed<E: Display>(operation: impl Display) -> impl FnOnce(E) -> String {
    move |error| format!("{operation}: {error}")
}

/// A count or size as SQLite stores it. Past `i64::MAX` it stays there.
fn integer(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn optional(value: Option<&str>) -> SqlValue {
    value.map_or(SqlValue::Null, SqlValue::from)
}

/// The text in column `column`, which the schema declares `NOT NULL`.
fn column_text(row: &Row, column: usize) -> String {
    row.text(column).unwrap_or_default().to_owned()
}

/// A count or size in column `column`, which is never negative.
fn column_count(row: &Row, column: usize) -> u64 {
    row.integer(column).unwrap_or_default().unsigned_abs()
}

fn column_format(row: &Row, column: usize) -> ClipFormat {
    format_from_name(&column_text(row, column)).expect("the schema's CHECK allows known names only")
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
