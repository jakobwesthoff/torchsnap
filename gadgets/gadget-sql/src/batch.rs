// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Batch statements and the transaction a gadget holds
//
// `execute-batch` prepares one statement and runs it for every row of
// a list. The host and the SDK's SQL fake run it through
// [`execute_batch`], so a gadget's test meets the statements, the
// transaction and the failing row the host gives it.
//
// A statement that begins, ends or nests a transaction would pull the
// transaction a gadget holds as a resource out from under its handle, so
// the host refuses those while the resource is open
// ([`refuse_transaction_control`]).
// =========================================================

use rusqlite::{Connection, Params, ffi};

use crate::statement::prepare_one;

/// A batch that did not run to its end.
#[derive(Debug)]
pub struct BatchFailure {
    /// The index of the row the batch stopped at. `None` when it stopped
    /// before the first row, or when ending its own transaction failed: no
    /// row of the batch stays then.
    pub row: Option<usize>,
    pub error: anyhow::Error,
}

/// The first word of `sql`, upper-cased, after the whitespace, comments
/// and semicolons that SQLite skips in front of a statement. `None` when
/// the text holds no word there.
fn leading_keyword(sql: &str) -> Option<String> {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, next)| next);
        } else if let Some(after) = rest.strip_prefix("/*") {
            // A comment SQLite never sees the end of runs to the end of the text.
            rest = after.split_once("*/").map_or("", |(_, next)| next);
        } else {
            break;
        }
    }
    let word: String = rest
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (!word.is_empty()).then_some(word)
}

/// A refusal that reads to the gadget as `invalid-statement`, the way the
/// host's own refusals of a statement do.
pub fn invalid_statement(message: String) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_AUTH), Some(message))
}

/// Refuses `sql` unless it is an INSERT, UPDATE, DELETE or REPLACE
/// statement. A `WITH` in front does not pass: it may lead to a SELECT.
pub fn refuse_unless_batchable(sql: &str) -> rusqlite::Result<()> {
    match leading_keyword(sql).as_deref() {
        Some("INSERT" | "UPDATE" | "DELETE" | "REPLACE") => Ok(()),
        found => Err(invalid_statement(format!(
            "execute-batch runs one INSERT, UPDATE, DELETE or REPLACE statement, not {}",
            found.unwrap_or("an empty statement")
        ))),
    }
}

/// Refuses `sql` when it begins, ends or nests a transaction. The host
/// asks while a transaction resource of the gadget is open.
pub fn refuse_transaction_control(sql: &str) -> rusqlite::Result<()> {
    match leading_keyword(sql).as_deref() {
        Some(word @ ("BEGIN" | "COMMIT" | "END" | "ROLLBACK" | "SAVEPOINT" | "RELEASE")) => {
            Err(invalid_statement(format!(
                "{word} is refused while a transaction is open: end it with its commit or rollback"
            )))
        }
        _ => Ok(()),
    }
}

/// Runs `sql` once for each of `rows` and returns the rows it changed in
/// all. `sql` must pass [`refuse_unless_batchable`] and
/// [`prepare_one`], and is prepared once.
///
/// On a connection with no transaction open the whole batch runs in one,
/// so a failing row undoes the rows before it. In a transaction of the
/// caller's the batch joins it: a failing row stops the batch, the rows
/// before it stay, and the caller decides.
///
/// `between_rows` runs before each row. An error from it stops the batch
/// at that row, which is how the host holds a batch to its call's deadline
/// and abort.
pub fn execute_batch<P: Params>(
    conn: &Connection,
    sql: &str,
    rows: impl IntoIterator<Item = P>,
    mut between_rows: impl FnMut() -> anyhow::Result<()>,
) -> Result<u64, BatchFailure> {
    let before_any_row = |error: anyhow::Error| BatchFailure { row: None, error };
    refuse_unless_batchable(sql).map_err(|e| before_any_row(e.into()))?;
    let mut statement = prepare_one(conn, sql).map_err(|e| before_any_row(e.into()))?;

    let own_transaction = conn.is_autocommit();
    if own_transaction {
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| before_any_row(e.into()))?;
    }

    let mut changed = 0u64;
    for (index, row) in rows.into_iter().enumerate() {
        let ran = between_rows()
            .and_then(|()| statement.execute(row).map_err(Into::into))
            .map(|count| changed += count as u64);
        if let Err(error) = ran {
            if own_transaction {
                roll_back(conn);
            }
            return Err(BatchFailure {
                row: Some(index),
                error,
            });
        }
    }

    if own_transaction && let Err(error) = conn.execute_batch("COMMIT") {
        roll_back(conn);
        return Err(before_any_row(error.into()));
    }
    Ok(changed)
}

/// Ends the transaction of a failed batch. SQLite has rolled a transaction
/// back itself after some failures (a full disk, an interrupt), and then
/// there is nothing left to end. A rollback that fails leaves the
/// transaction to the host, which rolls back what an instance left open
/// when the instance ends.
fn roll_back(conn: &Connection) {
    if !conn.is_autocommit() {
        match conn.execute_batch("ROLLBACK") {
            Ok(()) | Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
