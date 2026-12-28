// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The history of copied results in the gadget's database.

use crate::eval::{Calculation, ResultKind};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{Row, SqlHandle, SqlValue};

/// A cleanup that deletes at least this many rows is followed by a
/// `VACUUM`. SQLite keeps the pages of deleted rows in the file for reuse, so
/// a few rows a day cost nothing, but a long off period can delete a
/// month of history at once and leave a file that stays large.
pub(crate) const VACUUM_AFTER_DELETED_ROWS: u64 = 500;

pub(crate) fn history_entry_count() -> Result<i64, String> {
    let db = sql_storage::connection();
    let row = db
        .query_one("SELECT COUNT(*) FROM calc_history", &[])
        .map_err(|e| format!("count: {e}"))?;
    Ok(row.and_then(|row| row.integer(0)).unwrap_or(0))
}

pub(crate) fn clear_history() -> Result<(), String> {
    let db = sql_storage::connection();
    db.execute("DELETE FROM calc_history", &[])
        .map_err(|e| format!("delete: {e}"))?;
    Ok(())
}

// =========================================================
// Retention cleanup
// =========================================================

/// Delete history rows older than the configured retention
/// period. Runs on every tick of the `retention-cleanup` timer.
pub(crate) fn cleanup_expired_history(retention_days: u32) -> Result<(), String> {
    let days = retention_days.max(1);
    let db = sql_storage::connection();
    let deleted = db
        .execute(
            "DELETE FROM calc_history \
             WHERE computed_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)",
            &[SqlValue::Text(format!("-{days} days"))],
        )
        .map_err(|e| format!("delete expired: {e}"))?;
    if deleted >= VACUUM_AFTER_DELETED_ROWS {
        db.vacuum().map_err(|e| format!("vacuum: {e}"))?;
    }
    Ok(())
}

// =========================================================
// History storage
// =========================================================

/// Save a calculation to history with deduplication.
///
/// If the same expression already exists (by content hash),
/// its timestamp and result are bumped. Otherwise a new row
/// is inserted with a fresh ULID.
pub(crate) fn save_to_history(db: &SqlHandle, calculation: &Calculation) -> Result<(), String> {
    let expression = &calculation.expression;
    let content_hash = blake3::hash(expression.as_bytes()).to_hex().to_string();

    // Check for an existing entry with the same expression.
    let existing = db
        .query(
            "SELECT id FROM calc_history WHERE content_hash = ?",
            &[SqlValue::Text(content_hash.clone())],
        )
        .map_err(|e| format!("dedup query: {e}"))?;

    if existing.is_empty() {
        let id = ulid::Ulid::generate().to_string().to_lowercase();
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, content_hash) \
             VALUES (?, ?, ?, ?, ?)",
            &[
                SqlValue::Text(id),
                SqlValue::Text(expression.to_string()),
                SqlValue::Text(calculation.result.clone()),
                SqlValue::Text(calculation.kind.stored().to_owned()),
                SqlValue::Text(content_hash),
            ],
        )
        .map_err(|e| format!("insert: {e}"))?;
    } else {
        db.execute(
            "UPDATE calc_history \
             SET result = ?, result_type = ?, \
                 computed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE content_hash = ?",
            &[
                SqlValue::Text(calculation.result.clone()),
                SqlValue::Text(calculation.kind.stored().to_owned()),
                SqlValue::Text(content_hash),
            ],
        )
        .map_err(|e| format!("update: {e}"))?;
    }

    Ok(())
}

/// One row of the history.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HistoryRow {
    pub(crate) id: String,
    pub(crate) calculation: Calculation,
    pub(crate) computed_at_unix_seconds: i64,
}

impl HistoryRow {
    /// Columns in the order of [`HISTORY_COLUMNS`].
    pub(crate) fn from_row(row: &Row) -> Option<Self> {
        Some(HistoryRow {
            id: row.text(0)?.to_owned(),
            calculation: Calculation {
                expression: row.text(1)?.to_owned(),
                result: row.text(2)?.to_owned(),
                kind: ResultKind::from_stored(row.text(3).unwrap_or_default()),
            },
            computed_at_unix_seconds: row.integer(4).unwrap_or_default(),
        })
    }
}

/// What a history row is read as, the stored kind included.
pub(crate) const HISTORY_COLUMNS: &str =
    "id, expression, result, result_type, CAST(strftime('%s', computed_at) AS INTEGER)";

/// How many history rows one SQL query reads. The host refuses a result
/// of more than 16 MiB, which these rows pass at about 85,000 of them, so
/// the history is read in pages far below that.
pub(crate) const HISTORY_PAGE: usize = 2_000;

/// The whole history, newest first: what the calculator view lists and
/// matches against its query. It is read `page_size` rows at a time, so
/// no single result grows with the history.
///
/// Rows copied in the same instant are ordered by id, so each row comes
/// once across the pages even though the pages are cut by an offset.
pub(crate) fn read_history(db: &SqlHandle, page_size: usize) -> Result<Vec<HistoryRow>, String> {
    let page_size = page_size.max(1);
    let limit = i64::try_from(page_size).map_err(|e| format!("size a history page: {e}"))?;
    let mut history = Vec::new();
    // Rows the database returned, which can be more than `history` holds
    // as a row it cannot read as a history row is left out.
    let mut seen = 0_i64;
    loop {
        let rows = db
            .query(
                &format!(
                    "SELECT {HISTORY_COLUMNS} FROM calc_history \
                     ORDER BY computed_at DESC, id DESC LIMIT ? OFFSET ?"
                ),
                &[SqlValue::Integer(limit), SqlValue::Integer(seen)],
            )
            .map_err(|e| format!("read the history: {e}"))?;
        history.extend(rows.iter().filter_map(HistoryRow::from_row));
        if rows.len() < page_size {
            return Ok(history);
        }
        seen += limit;
    }
}

/// One history row by its id; `None` when it is gone.
pub(crate) fn load_history_row(db: &SqlHandle, id: &str) -> Result<Option<HistoryRow>, String> {
    let row = db
        .query_one(
            &format!("SELECT {HISTORY_COLUMNS} FROM calc_history WHERE id = ?"),
            &[SqlValue::Text(id.to_owned())],
        )
        .map_err(|e| format!("read a history entry: {e}"))?;
    Ok(row.as_ref().and_then(HistoryRow::from_row))
}

pub(crate) fn delete_history_row(db: &SqlHandle, id: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM calc_history WHERE id = ?",
        &[SqlValue::Text(id.to_owned())],
    )
    .map_err(|e| format!("remove a history entry: {e}"))?;
    Ok(())
}
