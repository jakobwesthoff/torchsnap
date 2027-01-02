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
//!   / `is_null` accessors, which every query returns.
//! - `From` conversions for `SqlValue`, so
//!   `vec![SqlValue::from("x"), SqlValue::from(42_i64)]` works
//!   without hand-written `Text(..)` / `Integer(..)` calls.
//! - `SqlValue::list` passes a list as one parameter, such as the ids of an
//!   `IN`.
//!
//! - `SqlHandle::execute_batch` runs one statement for many rows in one
//!   host call, and `SqlHandle::begin` starts a [`Transaction`] that the
//!   host rolls back when it is dropped. A `Transaction` dereferences to
//!   its handle, so a function that takes `&SqlHandle` runs in one too.
//!   `SqlHandle::transaction` runs a closure in one and ends it by the
//!   closure's result.
//!
//! Higher-level patterns (`derive(FromRow)`, named bind parameters) are
//! left for a future iteration once gadget authors actually motivate
//! them.

use std::io;
use std::marker::PhantomData;

use crate::blobs::Blob;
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
    /// Every later call but [`SqlHandle::open_blob`], a query included, then
    /// fails with [`SqlError::InvalidStatement`] until the gadget ends the
    /// transaction: with a `ROLLBACK` statement after its own `BEGIN`, or by
    /// rolling back or dropping its [`Transaction`]. A commit then fails
    /// and ends the transaction as well.
    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        let params = to_host(params);
        self.open()?.execute(sql, &params).map_err(Into::into)
    }

    /// Execute a SELECT and return all matching rows, each with its column
    /// values in the order of the SELECT.
    pub fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Row>, SqlError> {
        let params = to_host(params);
        self.open()?
            .query(sql, &params)
            .map(|rows| {
                rows.into_iter()
                    .map(|row| Row(row.into_iter().map(Into::into).collect()))
                    .collect()
            })
            .map_err(Into::into)
    }

    /// The first row of [`SqlHandle::query`], or `None` if there is none.
    pub fn query_one(&self, sql: &str, params: &[SqlValue]) -> Result<Option<Row>, SqlError> {
        Ok(self.query(sql, params)?.into_iter().next())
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

    /// Runs `work` in a transaction and ends it for you: an `Ok` commits, an
    /// `Err` rolls back, also one that `?` returns. You get the value of
    /// `work`, or the first error. A begin or a commit that fails becomes
    /// your error type through its `From<SqlError>`.
    ///
    /// The transaction is [`BeginMode::Immediate`]: it takes the write lock
    /// at once, so a lock that another connection holds fails the begin, and
    /// `work` does not run. While another transaction is open the call fails
    /// with [`SqlError::InvalidStatement`]. Call [`SqlHandle::begin`] for a
    /// deferred transaction, for one that you hold across an `.await`, or to
    /// roll back without an error.
    ///
    /// Write out the return type of the closure, as below. Your error type
    /// can be any that takes a [`SqlError`], and the `?` inside the closure
    /// does not say which one you mean.
    ///
    /// ```
    /// use torchsnap_gadget_sdk::sql_storage::{self, SqlError};
    ///
    /// fn replace(word: &str) -> Result<(), Box<dyn std::error::Error>> {
    ///     let database = sql_storage::connection();
    ///     database.transaction(|transaction| -> Result<(), SqlError> {
    ///         transaction.execute("DELETE FROM words", &[])?;
    ///         transaction.execute("INSERT INTO words VALUES (?1)", &[word.into()])?;
    ///         Ok(())
    ///     })?;
    ///     Ok(())
    /// }
    /// ```
    pub fn transaction<T, E: From<SqlError>>(
        &self,
        work: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        // The early return of a `?` drops the transaction, which rolls back.
        let transaction = self.begin(BeginMode::Immediate)?;
        let value = work(&transaction)?;
        transaction.commit()?;
        Ok(value)
    }

    /// The blob stored under `key`, or `None`. You can keep the [`Blob`] and
    /// read it in later calls, until it is deleted. An open that reaches the
    /// call's time limit ends the call.
    pub fn open_blob(&self, key: &str) -> Result<Option<Blob>, SqlError> {
        let blob = self.open()?.open_blob(key)?;
        Ok(blob.map(|inner| Blob { inner }))
    }

    /// The keys of your stored blobs that sort after `after`, in byte order,
    /// at most 1,000. Without `after` the list starts at the first key. An
    /// empty list means there are no more, and a blob that a writer has not
    /// finished is left out.
    ///
    /// Use it to find blobs that no row of yours names any more. Start the
    /// next page after the last key of this one, which also works while you
    /// delete:
    ///
    /// ```
    /// use std::collections::HashSet;
    /// use torchsnap_gadget_sdk::sql_storage::{self, SqlError};
    ///
    /// fn delete_unused(used: &HashSet<String>) -> Result<(), SqlError> {
    ///     let database = sql_storage::connection();
    ///     let mut after: Option<String> = None;
    ///     loop {
    ///         let keys = database.blob_keys(after.as_deref())?;
    ///         let Some(last) = keys.last() else { return Ok(()) };
    ///         database.transaction(|transaction| -> Result<(), SqlError> {
    ///             for key in keys.iter().filter(|key| !used.contains(*key)) {
    ///                 transaction.delete_blob(key)?;
    ///             }
    ///             Ok(())
    ///         })?;
    ///         after = Some(last.clone());
    ///     }
    /// }
    /// ```
    pub fn blob_keys(&self, after: Option<&str>) -> Result<Vec<String>, SqlError> {
        self.open()?.blob_keys(after).map_err(Into::into)
    }

    /// Rebuild the database without the free pages that deleted rows left,
    /// so the file shrinks. It has no time limit, except in a call that a
    /// turn-off or a quit waits for, such as `stop`. Run it from `update`
    /// or a task, not from `query.answer`; it fails inside an open
    /// transaction.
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

/// A transaction on the gadget's connection, from [`SqlHandle::begin`] or
/// [`SqlHandle::transaction`].
/// It dereferences to the handle it borrows, whose statements run inside it,
/// so a function that takes `&SqlHandle` takes `&Transaction` too. End it
/// with [`Transaction::commit`] or [`Transaction::rollback`]; dropping it
/// does the second.
///
/// The handle's `begin`, `transaction` and `vacuum` are reachable as well, and
/// the host refuses them while the transaction is open.
pub struct Transaction<'handle> {
    handle: &'handle SqlHandle,
    inner: host::Transaction,
}

impl std::ops::Deref for Transaction<'_> {
    type Target = SqlHandle;

    fn deref(&self) -> &SqlHandle {
        self.handle
    }
}

impl Transaction<'_> {
    /// [`SqlHandle::execute_batch`], inside the transaction: it joins it
    /// and never ends it. A failing row stops the batch and the rows before
    /// it stay for the gadget to keep or roll back.
    pub fn execute_batch(&self, sql: &str, rows: &[Vec<SqlValue>]) -> Result<u64, BatchError> {
        let host = self.handle.open().map_err(BatchError::before_any_row)?;
        run_calls(host, sql, rows)
    }

    /// Stores the bytes of `content` under `key`. The host copies them, so
    /// the gadget never holds them. The commit of the transaction saves the
    /// blob, and [`SqlHandle::open_blob`] reads it back.
    ///
    /// A key has 1 to 128 bytes and holds one blob. A taken key fails with
    /// [`SqlError::Constraint`]. A database that has no room fails with
    /// [`SqlError::Full`] while it can still delete, so you can make room
    /// with [`Transaction::delete_blob`] and try again. Content that can no
    /// longer be read fails with [`SqlError::Other`]. A copy that reaches the
    /// call's time limit ends the call.
    pub fn put_blob(&self, key: &str, content: &Blob) -> Result<(), SqlError> {
        self.inner.put_blob(key, &content.inner).map_err(Into::into)
    }

    /// Takes `key` for a new blob that you write piece by piece. The rules of
    /// [`Transaction::put_blob`] for keys and room hold. One writer is open at
    /// a time. Finish or drop it before you commit:
    ///
    /// ```
    /// use std::io::Write;
    /// use torchsnap_gadget_sdk::sql_storage::{self, BeginMode};
    ///
    /// fn store(chunks: &[&[u8]]) -> Result<(), Box<dyn std::error::Error>> {
    ///     let database = sql_storage::connection();
    ///     let transaction = database.begin(BeginMode::Immediate)?;
    ///     let mut writer = transaction.create_blob("report")?;
    ///     for chunk in chunks {
    ///         writer.write_all(chunk)?;
    ///     }
    ///     writer.finish()?;
    ///     transaction.commit()?;
    ///     Ok(())
    /// }
    /// ```
    ///
    /// A commit with the writer still open does not compile:
    ///
    /// ```compile_fail,E0505
    /// use torchsnap_gadget_sdk::sql_storage::{self, BeginMode};
    ///
    /// fn store() -> Result<(), Box<dyn std::error::Error>> {
    ///     let database = sql_storage::connection();
    ///     let transaction = database.begin(BeginMode::Immediate)?;
    ///     let writer = transaction.create_blob("report")?;
    ///     // The writer borrows the transaction, which `commit` consumes.
    ///     transaction.commit()?;
    ///     Ok(())
    /// }
    /// ```
    pub fn create_blob(&self, key: &str) -> Result<BlobWriter<'_>, SqlError> {
        Ok(BlobWriter {
            inner: self.inner.create_blob(key)?,
            call_bytes: APPEND_CALL_BYTES,
            buffer_bytes: BUFFER_BYTES,
            buffer: Vec::new(),
            failure: None,
            _transaction: PhantomData,
        })
    }

    /// Deletes the blob under `key` and returns whether there was one. A
    /// statement cannot delete a blob.
    pub fn delete_blob(&self, key: &str) -> Result<bool, SqlError> {
        self.inner.delete_blob(key).map_err(Into::into)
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

// =========================================================
// A list as one parameter
// =========================================================

impl SqlValue {
    /// A list as one parameter, for a statement that looks for any number of
    /// values. The statement reads it with SQLite's `json_each`, which gives
    /// one row for each item:
    ///
    /// ```
    /// use torchsnap_gadget_sdk::sql_storage::{self, Row, SqlError, SqlValue};
    ///
    /// fn titles(ids: &[i64]) -> Result<Vec<Row>, SqlError> {
    ///     sql_storage::connection().query(
    ///         "SELECT title FROM notes WHERE id IN (SELECT value FROM json_each(?1))",
    ///         &[SqlValue::list(ids.iter().copied())],
    ///     )
    /// }
    /// ```
    ///
    /// Use it instead of one `?` for each value, as a long list of those makes
    /// a statement too large to run.
    ///
    /// Give the items the type of the column you compare them with: integers
    /// find nothing in a `TEXT` column. An empty list matches no row, so a
    /// `NOT IN` then matches every row. The rows come in the database's order,
    /// not in the list's.
    pub fn list<T: ListItem>(items: impl IntoIterator<Item = T>) -> SqlValue {
        let items: Vec<T> = items.into_iter().collect();
        SqlValue::Text(
            serde_json::to_string(&items).expect("integers and strings always serialize"),
        )
    }
}

/// What [`SqlValue::list`] takes: `i64`, `str`, `String` and references to
/// them.
pub trait ListItem: serde::Serialize + private::Sealed {}

impl ListItem for i64 {}
impl ListItem for str {}
impl ListItem for String {}
impl<T: ListItem + ?Sized> ListItem for &T {}

/// Keeps [`ListItem`] to the types whose JSON `json_each` reads back as the
/// value they were.
mod private {
    pub trait Sealed {}

    impl Sealed for i64 {}
    impl Sealed for str {}
    impl Sealed for String {}
    impl<T: Sealed + ?Sized> Sealed for &T {}
}

// =========================================================
// Blobs
// =========================================================

/// What one `append` hands the host, well below the 48 MiB a call may take,
/// as for a batch.
const APPEND_CALL_BYTES: usize = BATCH_CALL_BYTES;

/// What a writer collects before it calls the host: one chunk as the host
/// stores it, so that a gadget that writes token by token costs no more
/// calls than one that writes whole chunks.
const BUFFER_BYTES: usize = 1024 * 1024;

/// Writes one blob, from [`Transaction::create_blob`]. It is a [`Write`],
/// and [`BlobWriter::finish`] ends the blob. Write into it in pieces of any
/// size, also token by token from a serializer: it collects small pieces and
/// hands them to Torchsnap up to a mebibyte at a time.
///
/// So an error of the database can come at a later `write`, at `flush` or at
/// `finish`. A `write` and a `flush` give an [`io::Error`] that holds the
/// [`SqlError`]. The blob is gone then, and every later call of the writer
/// returns the same error. A writer that you drop before `finish` removes
/// the blob too.
///
/// [`Write`]: io::Write
pub struct BlobWriter<'transaction> {
    inner: host::BlobWriter,
    /// What one `append` takes at most.
    call_bytes: usize,
    /// What `buffer` holds at most.
    buffer_bytes: usize,
    /// The bytes the host does not have yet.
    buffer: Vec<u8>,
    /// Why an `append` failed. The host removes the blob then, so this
    /// answers every later call in place of the host.
    failure: Option<SqlError>,
    _transaction: PhantomData<&'transaction ()>,
}

impl io::Write for BlobWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check().map_err(io::Error::other)?;
        // A piece that would fill the buffer on its own goes straight to
        // the host, after the bytes written before it.
        if bytes.len() >= self.buffer_bytes {
            self.send().map_err(io::Error::other)?;
            let piece = &bytes[..bytes.len().min(self.call_bytes)];
            let appended = self.inner.append(piece);
            self.record(appended).map_err(io::Error::other)?;
            return Ok(piece.len());
        }
        if self.buffer.len() + bytes.len() > self.buffer_bytes {
            self.send().map_err(io::Error::other)?;
        }
        self.buffer.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.send().map_err(io::Error::other)
    }
}

impl BlobWriter<'_> {
    /// Ends the blob, so that [`SqlHandle::open_blob`] finds it. The commit of
    /// the transaction saves it.
    pub fn finish(mut self) -> Result<(), SqlError> {
        self.send()?;
        self.inner.finish().map_err(Into::into)
    }

    /// Hands the host the bytes that wait in the buffer.
    fn send(&mut self) -> Result<(), SqlError> {
        self.check()?;
        if self.buffer.is_empty() {
            return Ok(());
        }
        let sent = self.inner.append(&self.buffer);
        // Also after a failure, as the host removed the blob then.
        self.buffer.clear();
        self.record(sent)
    }

    /// Keeps why an `append` failed.
    fn record(&mut self, appended: Result<(), wit::SqlError>) -> Result<(), SqlError> {
        appended.map_err(|error| {
            let error = SqlError::from(error);
            self.failure = Some(error.clone());
            error
        })
    }

    fn check(&self) -> Result<(), SqlError> {
        self.failure.clone().map_or(Ok(()), Err)
    }
}

/// Keeps the borrow of the transaction until the writer is gone, so that a
/// commit with an open writer does not compile.
impl Drop for BlobWriter<'_> {
    fn drop(&mut self) {}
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
            Some(row) => write!(f, "run row {row} of the batch: {}", self.error),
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
#[derive(Debug, Clone, PartialEq)]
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

#[cfg(test)]
#[path = "sql_storage_tests.rs"]
mod tests;
