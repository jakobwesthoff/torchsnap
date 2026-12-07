// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The table that holds each job's checkpoint and status.

use super::{EndReason, JobError, JobStatus, Phase, Progress};
use crate::sql_storage::{Row, SqlError, SqlValue};

/// The table's name. The prefix is the SDK's; SQLite itself reserves only
/// `sqlite_`.
const TABLE: &str = "_torchsnap_jobs";

/// The checkpoint is the author's JSON. `phase` is one of `running`,
/// `cleaning`, `done` and `ended`, and `end_reason` holds the JSON of the
/// [`EndReason`] of the last two.
pub(super) const CREATE_TABLE: &str = "CREATE TABLE IF NOT EXISTS _torchsnap_jobs (\
     key TEXT PRIMARY KEY, \
     checkpoint TEXT NOT NULL, \
     phase TEXT NOT NULL, \
     end_reason TEXT, \
     done INTEGER NOT NULL, \
     total INTEGER, \
     detail TEXT, \
     attempts INTEGER NOT NULL, \
     started_at INTEGER NOT NULL, \
     updated_at INTEGER NOT NULL)";

/// A row of the table: the job's checkpoint as the author's JSON, and the
/// status a view reads.
pub(super) struct Stored {
    pub checkpoint: String,
    pub status: JobStatus,
}

/// Runs one query, on a connection or inside a transaction.
pub(super) type RunQuery<'a> =
    &'a dyn Fn(&str, &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError>;

/// Runs one statement, on a connection or inside a transaction.
pub(super) type RunExecute<'a> = &'a dyn Fn(&str, &[SqlValue]) -> Result<u64, SqlError>;

pub(super) fn ensure_table(execute: RunExecute<'_>) -> Result<(), SqlError> {
    execute(CREATE_TABLE, &[]).map(|_| ())
}

/// The row of `key`. A database without the table has no row, and a row
/// whose phase or end reason this version does not know is not one either:
/// a later version of the SDK may have written it.
pub(super) fn load(query: RunQuery<'_>, key: &str) -> Result<Option<Stored>, SqlError> {
    let sql = format!(
        "SELECT checkpoint, phase, end_reason, done, total, detail, attempts, started_at, \
         updated_at FROM {TABLE} WHERE key = ?1"
    );
    let rows = match query(&sql, &[key.into()]) {
        Ok(rows) => rows,
        Err(SqlError::InvalidStatement(text)) if text.contains("no such table") => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let Some(row) = rows.into_iter().next().map(Row) else {
        return Ok(None);
    };
    let decoded = decode(&row);
    if decoded.is_none() {
        crate::warn!("The status row of the job {key} is not one this SDK reads");
    }
    Ok(decoded)
}

fn decode(row: &Row) -> Option<Stored> {
    let end: Option<EndReason> = match row.text(2) {
        Some(json) => Some(serde_json::from_str(json).ok()?),
        None => None,
    };
    let phase = match (row.text(1)?, end) {
        ("running", None) => Phase::Running,
        ("cleaning", Some(reason)) => Phase::CleaningUp(reason),
        ("done", None) => Phase::Done,
        ("ended", Some(reason)) => Phase::Ended(reason),
        _ => return None,
    };
    Some(Stored {
        checkpoint: row.text(0)?.to_owned(),
        status: JobStatus {
            phase,
            progress: Progress {
                done: u64::try_from(row.integer(3)?).ok()?,
                total: row.integer(4).and_then(|total| u64::try_from(total).ok()),
                detail: row.text(5).map(str::to_owned),
            },
            attempts: u32::try_from(row.integer(6)?).ok()?,
            started_at_ms: row.integer(7)?,
            updated_at_ms: row.integer(8)?,
        },
    })
}

/// Write the row of `key`, replacing the one there.
pub(super) fn save(execute: RunExecute<'_>, key: &str, stored: &Stored) -> Result<(), JobError> {
    let (phase, end) = match &stored.status.phase {
        Phase::Running => ("running", None),
        Phase::CleaningUp(reason) => ("cleaning", Some(reason)),
        Phase::Done => ("done", None),
        Phase::Ended(reason) => ("ended", Some(reason)),
    };
    let end = match end {
        Some(reason) => SqlValue::Text(serde_json::to_string(reason)?),
        None => SqlValue::Null,
    };
    let progress = &stored.status.progress;
    let sql = format!(
        "INSERT OR REPLACE INTO {TABLE} (key, checkpoint, phase, end_reason, done, total, \
         detail, attempts, started_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
    );
    execute(
        &sql,
        &[
            key.into(),
            stored.checkpoint.as_str().into(),
            phase.into(),
            end,
            to_integer(progress.done),
            progress.total.map_or(SqlValue::Null, to_integer),
            progress
                .detail
                .as_deref()
                .map_or(SqlValue::Null, SqlValue::from),
            i64::from(stored.status.attempts).into(),
            stored.status.started_at_ms.into(),
            stored.status.updated_at_ms.into(),
        ],
    )?;
    Ok(())
}

/// A count as SQLite stores it. A job whose count passes `i64::MAX` is not
/// a job a gadget runs.
fn to_integer(count: u64) -> SqlValue {
    SqlValue::Integer(i64::try_from(count).unwrap_or(i64::MAX))
}
