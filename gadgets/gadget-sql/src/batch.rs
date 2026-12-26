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
//
// After some failures SQLite rolls back the whole transaction the failing
// statement ran in: a full database, an I/O error, running out of memory,
// an interrupt of a write that keeps no statement journal, a constraint
// resolved with ROLLBACK. The gadget's next statements would then run in
// autocommit mode, each committed at once, outside the transaction it
// believes it is in. So the host notes the rollback on the failing
// statement's error ([`RolledBackBySqlite`]) and refuses every call until
// the gadget ends the transaction ([`RolledBack`], [`after_rollback`]).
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

/// `sql` after the whitespace, comments and semicolons that SQLite skips
/// in front of a statement.
fn skip_blank(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, next)| next);
        } else if let Some(after) = rest.strip_prefix("/*") {
            // A comment SQLite never sees the end of runs to the end of the text.
            rest = after.split_once("*/").map_or("", |(_, next)| next);
        } else {
            return rest;
        }
    }
}

/// The word `rest` starts with, upper-cased, and the text after it. The
/// word is empty when `rest` starts with no letter.
fn next_word(rest: &str) -> (String, &str) {
    let length = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    (rest[..length].to_ascii_uppercase(), &rest[length..])
}

/// The first word of `sql`, upper-cased, after what [`skip_blank`] skips.
/// `None` when the text holds no word there.
fn leading_keyword(sql: &str) -> Option<String> {
    let (word, _) = next_word(skip_blank(sql));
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

/// How a statement ends the transaction it runs in, read from its leading
/// words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionEnd {
    /// `COMMIT` or `END`.
    Commit,
    /// `ROLLBACK` or `ROLLBACK TRANSACTION` with nothing after it.
    Rollback,
    /// `RELEASE`, `ROLLBACK TO` a savepoint, and a `ROLLBACK` with anything
    /// else after it. These end the transaction only when the savepoint
    /// began it.
    Savepoint,
}

/// How `sql` ends the transaction it runs in. `None` for a statement that
/// ends none.
pub fn transaction_end(sql: &str) -> Option<TransactionEnd> {
    let (first, rest) = next_word(skip_blank(sql));
    match first.as_str() {
        "COMMIT" | "END" => Some(TransactionEnd::Commit),
        "RELEASE" => Some(TransactionEnd::Savepoint),
        "ROLLBACK" => {
            let rest = skip_blank(rest);
            let rest = match next_word(rest) {
                (word, after) if word == "TRANSACTION" => skip_blank(after),
                _ => rest,
            };
            Some(if rest.is_empty() {
                TransactionEnd::Rollback
            } else {
                TransactionEnd::Savepoint
            })
        }
        _ => None,
    }
}

/// Marks the error of the statement whose failure made SQLite roll back
/// the transaction it ran in. The gadget reads it in the text of the
/// error's case.
#[derive(Debug)]
pub struct RolledBackBySqlite;

impl std::fmt::Display for RolledBackBySqlite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the statement failed and SQLite rolled the transaction back")
    }
}

impl std::error::Error for RolledBackBySqlite {}

/// A transaction of the gadget that SQLite rolled back and the gadget has
/// not ended yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RolledBack {
    /// Begun with a `BEGIN` or `SAVEPOINT` statement. A `ROLLBACK`
    /// statement ends it ([`after_rollback`]).
    Begun,
    /// Held as a resource. The resource's rollback, commit or drop ends it.
    Held,
}

impl RolledBack {
    /// The refusal of every call of the gadget until it ends the
    /// transaction, reads included: a read would see the database without
    /// the transaction's writes as if they were still in it.
    pub fn refusal(self) -> rusqlite::Error {
        let end = match self {
            Self::Begun => "ROLLBACK",
            Self::Held => "its rollback",
        };
        invalid_statement(format!(
            "SQLite rolled the transaction back when an earlier statement failed: \
             end it with {end} before running another statement"
        ))
    }
}

/// The failure of a commit that ends a transaction SQLite rolled back.
pub fn commit_after_rollback() -> rusqlite::Error {
    invalid_statement(
        "nothing was committed: SQLite rolled the transaction back \
         when an earlier statement failed"
            .to_owned(),
    )
}

/// What a statement of the gadget gets while a transaction it began with a
/// statement is one SQLite rolled back ([`RolledBack::Begun`]). No
/// statement runs: SQLite holds no transaction to end.
#[derive(Debug)]
pub enum AfterRollback {
    /// A `ROLLBACK` ends the transaction and succeeds.
    Ended,
    /// A `COMMIT` or `END` ends the transaction and fails with this error.
    EndedFailing(rusqlite::Error),
    /// Any other statement fails with this error, and the transaction
    /// stays to be ended.
    Refused(rusqlite::Error),
}

/// What `sql` gets while a transaction the gadget began with a statement is
/// one SQLite rolled back.
pub fn after_rollback(sql: &str) -> AfterRollback {
    match transaction_end(sql) {
        Some(TransactionEnd::Rollback) => AfterRollback::Ended,
        Some(TransactionEnd::Commit) => AfterRollback::EndedFailing(commit_after_rollback()),
        Some(TransactionEnd::Savepoint) | None => {
            AfterRollback::Refused(RolledBack::Begun.refusal())
        }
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
    let mut statement = prepare_one(conn, sql)
        .map_err(|e| before_any_row(e.into()))?
        .expect("`refuse_unless_batchable` refused a text without a statement");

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
