// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ergonomic wrappers around the host's `sql-storage` interface.
//!
//! This module has the gadget's own [`SqlHandle`], [`SqlValue`] and
//! [`SqlError`], so a gadget names no generated type. The WIT `sql-handle`
//! resource exposes a raw `query(sql, params) -> Vec<Vec<SqlValue>>` API;
//! real gadget code always wants typed column access, so this module
//! layers:
//!
//! - A `Row` newtype with `integer` / `text` / `real` / `blob`
//!   / `is_null` accessors.
//! - `query_one` / `query_all` helpers that hand back `Row`s.
//! - `From` conversions for `SqlValue`, so
//!   `vec![SqlValue::from("x"), SqlValue::from(42_i64)]` works
//!   without hand-written `Text(..)` / `Integer(..)` calls.
//!
//! - `SqlHandle::execute_batch` runs one statement for many rows in one
//!   host call, and `SqlHandle::begin` starts a [`Transaction`] that the
//!   host rolls back when it is dropped.
//!
//! Higher-level patterns (`derive(FromRow)`, named bind parameters) are
//! left for a future iteration once gadget authors actually motivate
//! them.

use crate::imports::sql_storage as host;
use crate::torchsnap::host::sql_storage as wit;

// =========================================================
// The values and errors of a gadget's database
// =========================================================

/// A value of SQLite's five storage classes.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl From<wit::SqlValue> for SqlValue {
    fn from(value: wit::SqlValue) -> Self {
        match value {
            wit::SqlValue::Null => Self::Null,
            wit::SqlValue::Integer(n) => Self::Integer(n),
            wit::SqlValue::Real(x) => Self::Real(x),
            wit::SqlValue::Text(text) => Self::Text(text),
            wit::SqlValue::Blob(bytes) => Self::Blob(bytes),
        }
    }
}

impl From<SqlValue> for wit::SqlValue {
    fn from(value: SqlValue) -> Self {
        match value {
            SqlValue::Null => Self::Null,
            SqlValue::Integer(n) => Self::Integer(n),
            SqlValue::Real(x) => Self::Real(x),
            SqlValue::Text(text) => Self::Text(text),
            SqlValue::Blob(bytes) => Self::Blob(bytes),
        }
    }
}

wit_error! {
    mirrors wit::SqlError;
    /// Why a statement or a connection failed. A statement the host had to give
    /// up because it did not stop at its time limit, and a database that needed
    /// more memory than a gadget may use, are no case of this: they end the call.
    /// A statement that stopped at its time limit and one stopped because the
    /// gadget is being turned off come back as `Other` with the reason, and the
    /// call goes on.
    ///
    /// Every case carries a text that names the call and gives SQLite's or the
    /// host's words, cut to 4 KiB. When the failure made SQLite roll back the
    /// transaction the statement ran in, the text says so.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum SqlError {
        /// The database has no room left: the disk is full, or the gadget's
        /// size bound is reached.
        Full(text: String) => "{text}",
        /// A value, a row or a result is longer than SQLite or the host
        /// allows, or the statement compiles to more instructions than a
        /// statement may.
        TooLarge(text: String) => "{text}",
        /// Another connection holds the database and the statement waited as
        /// long as it may.
        Busy(text: String) => "{text}",
        /// A constraint failed. SQLite's words name the constraint.
        Constraint(text: String) => "{text}",
        /// The statement does not parse, names what does not exist, is more
        /// than one statement, has the wrong number of parameters, goes past one
        /// of SQLite's limits on its shape (columns, function arguments,
        /// variables, the depth of an expression or of triggers), is a SELECT
        /// sent to `execute`, or is one the host does not run for a gadget.
        InvalidStatement(text: String) => "{text}",
        /// A failure no case above names.
        Other(text: String) => "{text}",
    }
}

// =========================================================
// The connection
// =========================================================

/// A connection to the gadget's database. If the host could not hand one
/// out, every call on it fails with the error it gave.
pub struct SqlHandle {
    inner: Result<host::SqlHandle, SqlError>,
}

/// The gadget's database. This never fails: when the host has no open
/// database for the gadget, it comes back as the error of every call on the
/// handle.
pub fn connection() -> SqlHandle {
    SqlHandle {
        inner: host::connection().map_err(Into::into),
    }
}

impl SqlHandle {
    fn open(&self) -> Result<&host::SqlHandle, SqlError> {
        self.inner.as_ref().map_err(Clone::clone)
    }

    /// Execute a statement that modifies data (INSERT, UPDATE, DELETE) and
    /// return the number of rows it changed.
    ///
    /// In a transaction, some failures make SQLite roll back the whole
    /// transaction: a full database, an interrupt at the call's time limit,
    /// a constraint resolved with `OR ROLLBACK`. The error's text says so.
    /// Every later call, a query included, then
    /// fails with [`SqlError::InvalidStatement`] until the gadget ends the
    /// transaction: with a `ROLLBACK` statement after its own `BEGIN`, or by
    /// rolling back or dropping its [`Transaction`]. A commit then fails
    /// and ends the transaction as well.
    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        let params = to_host(params);
        self.open()?.execute(sql, &params).map_err(Into::into)
    }

    /// Execute a SELECT and return all matching rows, each a list of
    /// column values in the order of the SELECT.
    pub fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        let params = to_host(params);
        self.open()?
            .query(sql, &params)
            .map(|rows| {
                rows.into_iter()
                    .map(|row| row.into_iter().map(Into::into).collect())
                    .collect()
            })
            .map_err(Into::into)
    }

    /// Run the one statement `sql`, an INSERT, UPDATE, DELETE or REPLACE,
    /// once for each of `rows` and return the rows it changed in all. The
    /// host prepares it once and runs it under the call's time limit, which
    /// is far faster than one [`SqlHandle::execute`] per row.
    ///
    /// With no transaction open, the whole batch is atomic: a failing row
    /// undoes the rows before it, and the error names the failing row by
    /// its index in `rows`. A batch too large for one host call is split
    /// into several, inside a transaction of the SDK's own so it stays
    /// atomic. In a transaction of the gadget's, with [`Transaction`] or its
    /// own `BEGIN`, the rows before a failing one stay in that transaction
    /// for the gadget to keep or roll back.
    pub fn execute_batch(&self, sql: &str, rows: &[Vec<SqlValue>]) -> Result<u64, BatchError> {
        let host = self.open().map_err(BatchError::before_any_row)?;
        if rows.len() < 2 || split_by_cost(rows, BATCH_CALL_BYTES).len() < 2 {
            return run_calls(host, sql, rows);
        }
        // Several calls: one transaction makes them one batch. When one is
        // open already, the batch joins it, which is the rule of a batch in
        // a transaction.
        let transaction = match host.begin(wit::BeginMode::Immediate) {
            Ok(transaction) => Some(transaction),
            Err(wit::SqlError::InvalidStatement(_)) => None,
            Err(error) => return Err(BatchError::before_any_row(error.into())),
        };
        let changed = run_calls(host, sql, rows)?;
        if let Some(transaction) = transaction {
            transaction
                .commit()
                .map_err(|error| BatchError::before_any_row(error.into()))?;
        }
        Ok(changed)
    }

    /// Begin a transaction. It fails with [`SqlError::InvalidStatement`]
    /// while another is open, one that the gadget began with a `BEGIN`
    /// statement included. While the transaction is open, a `BEGIN`,
    /// `COMMIT`, `END`, `ROLLBACK`, `SAVEPOINT` or `RELEASE` statement on
    /// the handle fails the same way.
    ///
    /// The host rolls the transaction back when it is dropped without a
    /// [`Transaction::commit`], also when the task that holds it is
    /// cancelled, so `?` on an error leaves nothing open.
    pub fn begin(&self, mode: BeginMode) -> Result<Transaction<'_>, SqlError> {
        let host = self.open()?;
        let inner = host.begin(mode.into())?;
        Ok(Transaction {
            handle: self,
            inner,
        })
    }

    /// Rebuild the database without the free pages that deleted rows left,
    /// so the file shrinks. Run it from `update` or a task, not from
    /// `query.answer`; it fails inside an open transaction.
    pub fn vacuum(&self) -> Result<(), SqlError> {
        self.open()?.vacuum().map_err(Into::into)
    }
}

/// When a transaction takes SQLite's write lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeginMode {
    /// With the first write.
    Deferred,
    /// At once, so a lock that another connection holds fails the begin and
    /// not a later write.
    Immediate,
}

impl From<BeginMode> for wit::BeginMode {
    fn from(mode: BeginMode) -> Self {
        match mode {
            BeginMode::Deferred => Self::Deferred,
            BeginMode::Immediate => Self::Immediate,
        }
    }
}

/// A transaction on the gadget's connection, from [`SqlHandle::begin`].
/// Its statements are those of the handle, which it borrows. End it with
/// [`Transaction::commit`] or [`Transaction::rollback`]; dropping it does
/// the second.
pub struct Transaction<'handle> {
    handle: &'handle SqlHandle,
    inner: host::Transaction,
}

impl Transaction<'_> {
    /// [`SqlHandle::execute`], inside the transaction. A failing statement
    /// leaves the transaction open, unless SQLite rolled it back (see
    /// [`SqlHandle::execute`]).
    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        self.handle.execute(sql, params)
    }

    /// [`SqlHandle::query`], inside the transaction.
    pub fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        self.handle.query(sql, params)
    }

    /// [`SqlHandle::execute_batch`], inside the transaction: it joins it
    /// and never ends it. A failing row stops the batch and the rows before
    /// it stay for the gadget to keep or roll back.
    pub fn execute_batch(&self, sql: &str, rows: &[Vec<SqlValue>]) -> Result<u64, BatchError> {
        let host = self.handle.open().map_err(BatchError::before_any_row)?;
        run_calls(host, sql, rows)
    }

    /// Commit the transaction. A commit that fails ends the transaction as
    /// a drop does: the host rolls it back.
    pub fn commit(self) -> Result<(), SqlError> {
        self.inner.commit().map_err(Into::into)
    }

    /// Roll the transaction back.
    pub fn rollback(self) -> Result<(), SqlError> {
        self.inner.rollback().map_err(Into::into)
    }
}

fn to_host(params: &[SqlValue]) -> Vec<wit::SqlValue> {
    params.iter().cloned().map(Into::into).collect()
}

// =========================================================
// Batches
// =========================================================

/// Why a batch stopped, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchError {
    /// The index in the whole list of the row the batch stopped at. `None`
    /// when it stopped before its first row (the statement is refused or
    /// does not prepare) or when ending its own transaction failed: no row
    /// of the batch stays then.
    pub row: Option<usize>,
    /// What went wrong.
    pub error: SqlError,
}

impl std::fmt::Display for BatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.row {
            Some(row) => write!(f, "row {row} of the batch: {}", self.error),
            None => write!(f, "{}", self.error),
        }
    }
}

impl std::error::Error for BatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

impl BatchError {
    fn before_any_row(error: SqlError) -> Self {
        Self { row: None, error }
    }

    /// The failure of a call that ran rows from `first` of the whole list.
    fn of_call(failure: wit::BatchError, first: usize) -> Self {
        Self {
            row: failure.row.map(|row| first + row as usize),
            error: failure.error.into(),
        }
    }
}

/// What the host's call may take of the lifted rows of one call. The host
/// stops a guest whose call passes 48 MiB of lifted data (ADR 0045), so a
/// batch is split well below that.
const BATCH_CALL_BYTES: usize = 8 * 1024 * 1024;

/// What a row takes in the host call beyond its values: the entry in the
/// outer list, which holds the inner list's pointer and length.
const ROW_COST: usize = 8;

/// What each value takes in the inner list, whatever its class.
const VALUE_COST: usize = 16;

/// The bytes the host lifts for `row`: its values, plus the text or the
/// blob behind each.
fn row_cost(row: &[SqlValue]) -> usize {
    ROW_COST
        + row
            .iter()
            .map(|value| {
                VALUE_COST
                    + match value {
                        SqlValue::Text(text) => text.len(),
                        SqlValue::Blob(bytes) => bytes.len(),
                        SqlValue::Null | SqlValue::Integer(_) | SqlValue::Real(_) => 0,
                    }
            })
            .sum::<usize>()
}

/// `rows` cut into runs, in order, of at most `budget` bytes of
/// [`row_cost`]. A row over the budget alone is a run of its own.
fn split_by_cost(rows: &[Vec<SqlValue>], budget: usize) -> Vec<&[Vec<SqlValue>]> {
    let mut calls = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (at, row) in rows.iter().enumerate() {
        let cost = row_cost(row);
        if at > start && used + cost > budget {
            calls.push(&rows[start..at]);
            start = at;
            used = 0;
        }
        used += cost;
    }
    if start < rows.len() {
        calls.push(&rows[start..]);
    }
    calls
}

fn rows_to_host(rows: &[Vec<SqlValue>]) -> Vec<Vec<wit::SqlValue>> {
    rows.iter().map(|row| to_host(row)).collect()
}

/// Runs `rows` in the calls [`split_by_cost`] makes of them, as part of
/// whatever transaction is open on `handle`. A failure names the row by its
/// index in all of `rows`.
fn run_calls(host: &host::SqlHandle, sql: &str, rows: &[Vec<SqlValue>]) -> Result<u64, BatchError> {
    let mut changed = 0u64;
    let mut first = 0;
    // A batch with no rows is still one call, which checks the statement.
    let calls = if rows.is_empty() {
        vec![rows]
    } else {
        split_by_cost(rows, BATCH_CALL_BYTES)
    };
    for call in calls {
        changed += host
            .execute_batch(sql, &rows_to_host(call))
            .map_err(|failure| BatchError::of_call(failure, first))?;
        first += call.len();
    }
    Ok(changed)
}

// =========================================================
// Row — typed read-side accessor
// =========================================================

/// A single query result row, positional by column index.
///
/// Each accessor returns `None` when the column doesn't exist
/// OR when the stored value is of a different storage class;
/// gadgets that need to distinguish "missing column" from
/// "wrong type" can match on the underlying `Vec<SqlValue>`
/// directly (it's a public field).
pub struct Row(pub Vec<SqlValue>);

impl Row {
    /// Read a column as an `INTEGER`. Returns `None` for any
    /// non-integer storage class (including `NULL`).
    pub fn integer(&self, idx: usize) -> Option<i64> {
        match self.0.get(idx) {
            Some(SqlValue::Integer(n)) => Some(*n),
            _ => None,
        }
    }

    /// Read a column as a `TEXT`. Returns `None` for non-text
    /// values (including `NULL`).
    pub fn text(&self, idx: usize) -> Option<&str> {
        match self.0.get(idx) {
            Some(SqlValue::Text(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Read a column as a `REAL`. Returns `None` for non-real
    /// values (including `NULL`).
    pub fn real(&self, idx: usize) -> Option<f64> {
        match self.0.get(idx) {
            Some(SqlValue::Real(f)) => Some(*f),
            _ => None,
        }
    }

    /// Read a column as a `BLOB`. Returns `None` for non-blob
    /// values (including `NULL`).
    pub fn blob(&self, idx: usize) -> Option<&[u8]> {
        match self.0.get(idx) {
            Some(SqlValue::Blob(b)) => Some(b.as_slice()),
            _ => None,
        }
    }

    /// `true` for `NULL` columns AND for columns beyond the
    /// row's width. The latter keeps callers that scan a
    /// sparse-ish column list from tripping on index errors.
    pub fn is_null(&self, idx: usize) -> bool {
        matches!(self.0.get(idx), Some(SqlValue::Null) | None)
    }
}

// =========================================================
// SqlValue construction
//
// `From` instead of a trait full of `v()` / `to_sql()`
// helpers — gadget call sites then read
// `&[SqlValue::from(expr), SqlValue::from(days)]` which is
// marginally more keystrokes than a custom helper but
// doesn't pollute the namespace, and survives type inference
// so literal integers need an explicit suffix.
// =========================================================

impl From<&str> for SqlValue {
    fn from(s: &str) -> Self {
        SqlValue::Text(s.to_owned())
    }
}

impl From<String> for SqlValue {
    fn from(s: String) -> Self {
        SqlValue::Text(s)
    }
}

impl From<i64> for SqlValue {
    fn from(n: i64) -> Self {
        SqlValue::Integer(n)
    }
}

impl From<f64> for SqlValue {
    fn from(f: f64) -> Self {
        SqlValue::Real(f)
    }
}

impl From<Vec<u8>> for SqlValue {
    fn from(b: Vec<u8>) -> Self {
        SqlValue::Blob(b)
    }
}

// =========================================================
// Query helpers
//
// `query_all` / `query_one` wrap the raw handle call and
// collect rows into the `Row` newtype so column access goes
// through the typed accessors above.
// =========================================================

/// Run a SELECT and collect every row.
pub fn query_all(db: &SqlHandle, sql: &str, params: &[SqlValue]) -> Result<Vec<Row>, SqlError> {
    db.query(sql, params)
        .map(|rows| rows.into_iter().map(Row).collect())
}

/// Run a SELECT and return the first row (or `None` if
/// empty). Convenience wrapper around [`query_all`].
pub fn query_one(db: &SqlHandle, sql: &str, params: &[SqlValue]) -> Result<Option<Row>, SqlError> {
    Ok(query_all(db, sql, params)?.into_iter().next())
}

#[cfg(test)]
#[path = "sql_storage_tests.rs"]
mod tests;
