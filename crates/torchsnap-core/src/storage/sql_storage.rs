// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SQL Storage
//
// Lightweight wrapper around a single SQLite database with
// WAL-mode pragmas and schema migration support. Each gadget
// gets its own database file; this struct manages the
// connection, configuration, and migration lifecycle.
//
// The public API uses `SqlValue` and `SqlRow` instead of
// rusqlite types, so callers never depend on the underlying
// database driver. This abstraction is designed to be
// serde-serializable for a future WASM gadget boundary.
//
// Gadgets send SQL verbatim, so every connection is confined
// to its own database file (see `torchsnap_gadget_sql::confine`).
// =========================================================

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use rusqlite::limits::Limit;
use rusqlite::{Connection, Transaction, TransactionBehavior};
use rusqlite_migration::{M, Migrations};
use torchsnap_gadget_sql::limits;

// =========================================================
// SqlValue — query parameters
// =========================================================

/// A database value that can be used as a query parameter or
/// read from a result row. Maps to SQLite's five storage
/// classes.
///
/// All variants use owned types so the value can be serialized
/// across a WASM boundary without lifetime concerns.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
    /// A list of values for use with SQL `IN (?)` clauses.
    ///
    /// When `execute` or `query_map` encounters a `List` parameter, it
    /// expands the single `?` placeholder in the SQL into `?, ?, ...`
    /// (one per element) and flattens the values into the bind array.
    /// This keeps caller SQL clean and injection-safe.
    ///
    /// An empty list expands to a single `NULL` to avoid the SQL
    /// syntax error from `IN ()`. Nested `List` values are not
    /// supported — all elements must be scalar variants.
    List(Vec<SqlValue>),
}

// Convenience conversions so callers can write:
//   &[val("hello"), val(42)]
// instead of:
//   &[SqlValue::Text("hello".into()), SqlValue::Integer(42)]

impl From<&str> for SqlValue {
    fn from(s: &str) -> Self {
        SqlValue::Text(s.to_string())
    }
}

impl From<String> for SqlValue {
    fn from(s: String) -> Self {
        SqlValue::Text(s)
    }
}

impl From<i64> for SqlValue {
    fn from(v: i64) -> Self {
        SqlValue::Integer(v)
    }
}

impl From<f64> for SqlValue {
    fn from(v: f64) -> Self {
        SqlValue::Real(v)
    }
}

impl From<Vec<u8>> for SqlValue {
    fn from(v: Vec<u8>) -> Self {
        SqlValue::Blob(v)
    }
}

impl From<bool> for SqlValue {
    fn from(v: bool) -> Self {
        SqlValue::Integer(v as i64)
    }
}

impl<T: Into<SqlValue>> From<Option<T>> for SqlValue {
    fn from(v: Option<T>) -> Self {
        match v {
            Some(inner) => inner.into(),
            None => SqlValue::Null,
        }
    }
}

/// Convert `SqlValue` to a rusqlite-compatible parameter.
///
/// `List` is never bound directly — it is expanded before reaching
/// rusqlite. Attempting to bind a `List` is a programming error.
impl rusqlite::types::ToSql for SqlValue {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        use rusqlite::types::{ToSqlOutput, Value};
        match self {
            SqlValue::Null => Ok(ToSqlOutput::Owned(Value::Null)),
            SqlValue::Integer(i) => Ok(ToSqlOutput::Owned(Value::Integer(*i))),
            SqlValue::Real(f) => Ok(ToSqlOutput::Owned(Value::Real(*f))),
            SqlValue::Text(s) => Ok(ToSqlOutput::Owned(Value::Text(s.clone()))),
            SqlValue::Blob(b) => Ok(ToSqlOutput::Owned(Value::Blob(b.clone()))),
            SqlValue::List(_) => panic!("List values must be expanded before binding"),
        }
    }
}

// =========================================================
// SqlRow — result row access
// =========================================================

/// A result row with type-safe column access.
///
/// Wraps a materialized row of `SqlValue` columns. The row
/// mapper closure receives this instead of a rusqlite `Row`,
/// keeping the database driver out of the public API.
pub struct SqlRow {
    columns: Vec<SqlValue>,
}

impl SqlRow {
    /// What the row holds in memory, roughly: [`ROW_OVERHEAD`] and
    /// [`cell_cost`] summed over the columns.
    fn size_in_bytes(&self) -> usize {
        ROW_OVERHEAD
            + self
                .columns
                .iter()
                .map(|value| {
                    cell_cost(match value {
                        SqlValue::Text(text) => text.len(),
                        SqlValue::Blob(bytes) => bytes.len(),
                        _ => 0,
                    })
                })
                .sum::<usize>()
    }

    /// Read a column by index, converting to the target type.
    ///
    /// Returns an error if the index is out of bounds or the
    /// value cannot be converted to `T`.
    pub fn get<T: FromSqlValue>(&self, index: usize) -> Result<T> {
        let value = self
            .columns
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("column index {index} out of bounds"))?;
        T::from_sql_value(value).ok_or_else(|| anyhow::anyhow!("column {index}: type mismatch"))
    }

    /// Borrow the materialized column slice. Used by the
    /// WASM SQL bridge to forward result rows across the
    /// WIT boundary without going through the typed
    /// `FromSqlValue` accessor.
    ///
    /// Crate-private on purpose: any caller outside the
    /// crate should use the typed `get<T>` accessor instead
    /// — bypassing it should be a deliberate decision the
    /// boundary code makes, not a casual choice. Promote to
    /// `pub` only if a future external caller has a
    /// genuine reason and acknowledges the typed-accessor
    /// trade-off.
    pub(crate) fn columns(&self) -> &[SqlValue] {
        &self.columns
    }
}

/// What one result cell costs in memory: the room of a [`SqlValue`], which
/// every cell takes whatever it holds, plus the length of its text or blob.
fn cell_cost(len: usize) -> usize {
    std::mem::size_of::<SqlValue>() + len
}

/// What a result row costs besides its cells: the `Vec` that holds them.
const ROW_OVERHEAD: usize = std::mem::size_of::<SqlRow>();

/// The length of the text or blob of a cell, zero for the other types.
fn value_len(value: rusqlite::types::ValueRef<'_>) -> usize {
    match value {
        rusqlite::types::ValueRef::Text(bytes) | rusqlite::types::ValueRef::Blob(bytes) => {
            bytes.len()
        }
        _ => 0,
    }
}

/// A result row that holds more than the cap a gadget's statement may
/// collect.
#[derive(Debug, thiserror::Error)]
#[error("the result is larger than {0} bytes")]
pub(crate) struct RowTooLarge(usize);

/// How much of a statement's result cap a row may still take.
#[derive(Clone, Copy)]
struct ResultRoom {
    /// The whole cap, which the error names.
    cap: usize,
    /// What is left of it after the rows collected so far.
    left: usize,
}

/// Materialize a rusqlite `Row` into a `SqlRow` by reading all
/// columns as generic `Value`s. With a `room`, the lengths of the
/// columns are added up first and a row over what is left of the cap is
/// refused before any column is copied: `SQLITE_LIMIT_LENGTH` limits one
/// value, so a row of many columns can still be as large as the columns
/// allow.
fn materialize_row(row: &rusqlite::Row<'_>, room: Option<ResultRoom>) -> rusqlite::Result<SqlRow> {
    let count = row.as_ref().column_count();

    if let Some(room) = room {
        let mut total = ROW_OVERHEAD;
        for i in 0..count {
            total = total.saturating_add(cell_cost(value_len(row.get_ref(i)?)));
            if total > room.left {
                return Err(rusqlite::Error::ToSqlConversionFailure(Box::new(
                    RowTooLarge(room.cap),
                )));
            }
        }
    }

    let mut columns = Vec::with_capacity(count);
    for i in 0..count {
        let value: rusqlite::types::Value = row.get(i)?;
        columns.push(match value {
            rusqlite::types::Value::Null => SqlValue::Null,
            rusqlite::types::Value::Integer(i) => SqlValue::Integer(i),
            rusqlite::types::Value::Real(f) => SqlValue::Real(f),
            rusqlite::types::Value::Text(s) => SqlValue::Text(s),
            rusqlite::types::Value::Blob(b) => SqlValue::Blob(b),
        });
    }

    Ok(SqlRow { columns })
}

// =========================================================
// FromSqlValue — type extraction from SqlValue
// =========================================================

/// Extract a typed value from a `SqlValue`. Implemented for
/// common Rust types that map to SQLite storage classes.
pub trait FromSqlValue: Sized {
    fn from_sql_value(value: &SqlValue) -> Option<Self>;
}

impl FromSqlValue for String {
    fn from_sql_value(value: &SqlValue) -> Option<Self> {
        match value {
            SqlValue::Text(s) => Some(s.clone()),
            _ => None,
        }
    }
}

impl FromSqlValue for i64 {
    fn from_sql_value(value: &SqlValue) -> Option<Self> {
        match value {
            SqlValue::Integer(i) => Some(*i),
            _ => None,
        }
    }
}

impl FromSqlValue for f64 {
    fn from_sql_value(value: &SqlValue) -> Option<Self> {
        match value {
            SqlValue::Real(f) => Some(*f),
            SqlValue::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }
}

impl FromSqlValue for bool {
    fn from_sql_value(value: &SqlValue) -> Option<Self> {
        match value {
            SqlValue::Integer(i) => Some(*i != 0),
            _ => None,
        }
    }
}

impl FromSqlValue for Vec<u8> {
    fn from_sql_value(value: &SqlValue) -> Option<Self> {
        match value {
            SqlValue::Blob(b) => Some(b.clone()),
            _ => None,
        }
    }
}

impl<T: FromSqlValue> FromSqlValue for Option<T> {
    fn from_sql_value(value: &SqlValue) -> Option<Self> {
        match value {
            SqlValue::Null => Some(None),
            _ => Some(T::from_sql_value(value)),
        }
    }
}

// =========================================================
// SqlStorage
// =========================================================

/// Per-gadget SQLite database with WAL mode and migrations.
///
/// The connection is protected by a `Mutex` so the struct can
/// be shared across threads via `Arc`. All methods lock the
/// mutex, prepare the statement, execute, and wrap errors with
/// `anyhow::Context`.
pub struct SqlStorage {
    conn: Mutex<Connection>,
}

impl SqlStorage {
    /// Open (or create) a database at `db_path`, configure
    /// pragmas for performance and correctness, confine the
    /// connection to this one file, and run any pending schema
    /// migrations.
    ///
    /// `migrations` is a slice of SQL strings, each representing
    /// one forward migration step. They are applied in order and
    /// tracked by `rusqlite_migration` so each runs at most once.
    pub fn open(db_path: PathBuf, migrations: &[&str]) -> Result<Self> {
        Self::open_with(db_path, migrations, None)
    }

    /// [`SqlStorage::open`] with the migrations under `bounds`, for a gadget
    /// whose migrations come from its manifest.
    pub fn open_bounded(
        db_path: PathBuf,
        migrations: &[&str],
        bounds: &StatementBounds,
    ) -> Result<Self> {
        Self::open_with(db_path, migrations, Some(bounds))
    }

    fn open_with(
        db_path: PathBuf,
        migrations: &[&str],
        bounds: Option<&StatementBounds>,
    ) -> Result<Self> {
        let mut conn = open_confined(&db_path)?;
        run_migrations(&mut conn, migrations, bounds)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Lock the connection. A panic inside a transaction closure
    /// poisons the mutex while the rusqlite `Transaction` rolls back
    /// on unwind, so the connection behind a poisoned lock is
    /// consistent and stays usable.
    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Execute a statement that modifies data (INSERT, UPDATE,
    /// DELETE). Returns the number of rows affected.
    ///
    /// Supports `SqlValue::List` parameters — see [`expand_params`]
    /// for how `IN (?)` clauses are handled.
    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<usize> {
        execute_on(&self.connection(), sql, params)
    }

    /// Execute a query and map each result row into `T` using
    /// the provided closure.
    ///
    /// Each row is materialized into a `SqlRow` before being
    /// passed to the mapper, so the closure never touches
    /// rusqlite types.
    ///
    /// Supports `SqlValue::List` parameters — see [`expand_params`]
    /// for how `IN (?)` clauses are handled.
    pub fn query_map<T>(
        &self,
        sql: &str,
        params: &[SqlValue],
        f: impl FnMut(&SqlRow) -> Result<T>,
    ) -> Result<Vec<T>> {
        query_map_on(&self.connection(), sql, params, None, f)
    }

    /// [`SqlStorage::execute`] under `bounds`.
    pub fn execute_bounded(
        &self,
        sql: &str,
        params: &[SqlValue],
        bounds: &StatementBounds,
    ) -> Result<usize> {
        let conn = self.connection();
        let guard = BoundsGuard::install(&conn, bounds, None)?;
        let result = execute_on(&conn, sql, params);
        guard.report(result)
    }

    /// [`SqlStorage::query_map`] under `bounds`.
    pub fn query_map_bounded<T>(
        &self,
        sql: &str,
        params: &[SqlValue],
        bounds: &StatementBounds,
        f: impl FnMut(&SqlRow) -> Result<T>,
    ) -> Result<Vec<T>> {
        let conn = self.connection();
        let guard = BoundsGuard::install(&conn, bounds, None)?;
        let result = query_map_on(&conn, sql, params, Some(bounds), f);
        guard.report(result)
    }

    // =========================================================
    // Transactions
    //
    // The storage is shared between threads through one
    // connection, and SQLite transactions belong to a connection,
    // not to a thread. A transaction therefore holds the
    // connection lock from BEGIN to COMMIT: statements from other
    // threads wait until it ends instead of joining it and being
    // rolled back with it.
    // =========================================================

    /// Execute `f` inside a transaction. `f` issues its statements
    /// through the `SqlTransaction` it receives. On `Ok` the
    /// transaction commits; on `Err`, or when `f` panics, it rolls
    /// back. Transactions do not nest, and `f` must not call this
    /// `SqlStorage` itself: the connection is locked, so that call
    /// deadlocks or panics.
    ///
    /// The transaction starts with `BEGIN IMMEDIATE`, taking the
    /// database write lock up front, so a second connection to the
    /// same file waits for it under `busy_timeout`.
    ///
    /// ```ignore
    /// storage.transaction(|tx| {
    ///     tx.execute("INSERT INTO t (v) VALUES (?)", &[val("a")])?;
    ///     tx.execute("INSERT INTO t (v) VALUES (?)", &[val("b")])?;
    ///     Ok(())
    /// })?;
    /// ```
    pub fn transaction<T>(&self, f: impl FnOnce(&SqlTransaction<'_>) -> Result<T>) -> Result<T> {
        let mut conn = self.connection();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .context("begin transaction")?;
        let handle = SqlTransaction { tx };

        // Dropping the handle on `Err` rolls the transaction back.
        let value = f(&handle)?;
        handle.tx.commit().context("commit transaction")?;
        Ok(value)
    }

    /// Rolls back a transaction that a caller began with its own `BEGIN`
    /// and left open. Returns whether one was open.
    pub fn rollback_open_transaction(&self) -> Result<bool> {
        let conn = self.connection();
        if conn.is_autocommit() {
            return Ok(false);
        }
        conn.execute_batch("ROLLBACK")
            .context("roll back the open transaction")?;
        Ok(true)
    }
}

/// The limits a statement of a guest runs under.
#[derive(Debug, Clone)]
pub struct StatementBounds {
    /// The statement is interrupted once this instant has passed.
    pub deadline: std::time::Instant,
    /// The most a statement may collect or hold in one value, in bytes.
    pub max_result_bytes: usize,
    /// When this flag is set the statement is interrupted at once, whatever
    /// the deadline says. `None` for a statement nobody can end from outside.
    pub abort: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// What a gadget's connection adds to a statement's bounds: `cut`, set
/// when the statement's caller gave it up, and the slot where the
/// connection's busy handler finds the bounds of the statement that runs.
#[derive(Clone, Copy)]
pub(super) struct GuestStatement<'a> {
    pub(super) cut: &'a std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) clock: &'a std::sync::Arc<ClockSlot>,
}

/// The bounds of the running statement, for code that runs inside it:
/// the busy handler of a gadget's connection and its migrations' stop.
#[derive(Default)]
pub(super) struct ClockSlot(
    Mutex<Option<StatementClock>>,
    /// How often the connection's busy handler was called, and a signal
    /// on each call, for tests that must know a statement waits for a lock.
    #[cfg(test)]
    pub(super) (Mutex<usize>, std::sync::Condvar),
);

impl ClockSlot {
    fn set(&self, clock: Option<StatementClock>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = clock;
    }

    /// The bounds of the statement that runs, `None` between statements.
    pub(super) fn current(&self) -> Option<StatementClock> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[derive(Clone)]
pub(super) struct StatementClock {
    deadline: std::time::Instant,
    /// Flags that end the statement at once: the gadget's abort and the
    /// cut of a statement its caller gave up.
    stops: Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl StatementClock {
    /// Whether the statement must end now.
    pub(super) fn ran_out(&self) -> bool {
        std::time::Instant::now() >= self.deadline
            || self
                .stops
                .iter()
                .any(|stop| stop.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Records that the statement ended for its bounds, so its error names
    /// them as the progress handler's does.
    pub(super) fn mark_interrupted(&self) {
        self.interrupted
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The statements of one transaction, handed to the closure of
/// [`SqlStorage::transaction`].
pub struct SqlTransaction<'conn> {
    tx: Transaction<'conn>,
}

impl SqlTransaction<'_> {
    /// Same as [`SqlStorage::execute`], inside the transaction.
    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<usize> {
        execute_on(&self.tx, sql, params)
    }

    /// Same as [`SqlStorage::query_map`], inside the transaction.
    pub fn query_map<T>(
        &self,
        sql: &str,
        params: &[SqlValue],
        f: impl FnMut(&SqlRow) -> Result<T>,
    ) -> Result<Vec<T>> {
        query_map_on(&self.tx, sql, params, None, f)
    }
}

// =========================================================
// Opening and migrating
// =========================================================

/// Open (or create) the database at `db_path`, configured and confined.
///
/// Gadget databases and the host's own stores share this path, and no host
/// store attaches databases or vacuums, so every connection is confined. It
/// happens before the migrations because a gadget's migrations come from
/// its manifest and are gadget SQL too.
pub(super) fn open_confined(db_path: &std::path::Path) -> Result<Connection> {
    // The memory bound of gadget databases must be in place before SQLite
    // initializes in this process's first open. A host store opens whether
    // or not it could be installed; a gadget database checks it itself.
    crate::best_effort::discard(
        super::guest_sql::alloc::ensure_installed(),
        "a gadget database refuses to open without it and says so",
    );
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).context("create database directory")?;
    }
    let conn = Connection::open(db_path).with_context(|| format!("open {}", db_path.display()))?;
    configure_connection(&conn).context("configure database connection")?;
    torchsnap_gadget_sql::confine::confine_connection(&conn)
        .context("confine database connection")?;
    Ok(conn)
}

/// A connection to `db_path` outside any storage, for a test that looks at
/// a database as another process would. The memory bound of gadget
/// databases is installed first, as the first open of SQLite in a process
/// must do.
#[cfg(test)]
pub(crate) fn raw_connection(db_path: &std::path::Path) -> Connection {
    super::guest_sql::alloc::ensure_installed().expect("the memory bound installs");
    Connection::open(db_path).expect("open the database")
}

/// Run the `migrations` of a host store that have not run yet, under
/// `bounds` when given.
fn run_migrations(
    conn: &mut Connection,
    migrations: &[&str],
    bounds: Option<&StatementBounds>,
) -> Result<()> {
    let migration_set: Vec<M<'_>> = migrations.iter().map(|sql| M::up(sql)).collect();
    let migrations = Migrations::new(migration_set);
    migrate_bounded(conn, bounds, None, |conn| {
        migrations
            .to_latest(conn)
            .context("run database migrations")
    })
}

/// Runs `migrate` under `bounds` when given, with what a gadget's
/// connection adds to them (`guest`).
pub(super) fn migrate_bounded(
    conn: &mut Connection,
    bounds: Option<&StatementBounds>,
    guest: Option<GuestStatement<'_>>,
    migrate: impl FnOnce(&mut Connection) -> Result<()>,
) -> Result<()> {
    let installed = bounds
        .map(|bounds| InstalledBounds::install(conn, bounds, guest))
        .transpose()
        .context("bound the database migrations")?;
    let migrated = migrate(conn);
    match &installed {
        Some(installed) => {
            let migrated = installed.report(migrated);
            installed.remove(conn);
            migrated
        }
        None => migrated,
    }
}

// =========================================================
// Statement execution
// =========================================================

pub(super) fn execute_on(conn: &Connection, sql: &str, params: &[SqlValue]) -> Result<usize> {
    let (expanded_sql, flat_params) =
        expand_params(sql, params).context("expand the SQL parameters")?;
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = flat_params
        .iter()
        .map(|v| v as &dyn rusqlite::types::ToSql)
        .collect();
    let changed = torchsnap_gadget_sql::statement::prepare_one(conn, &expanded_sql)
        .and_then(|mut statement| statement.execute(param_refs.as_slice()))
        .context("execute SQL statement")?;
    refuse_a_schema_with_an_internal_index(conn)?;
    Ok(changed)
}

/// After a gadget's statement that changed the schema: an index or a
/// trigger that sits on an internal table of a full-text table now, however
/// it got there, ends the statement with an error that the database takes
/// for its end (`GuestDatabase`). A statement of the host's own stores sees
/// no change here, since only a gadget's authorizer records one.
fn refuse_a_schema_with_an_internal_index(conn: &Connection) -> Result<()> {
    let looked = torchsnap_gadget_sql::internal_index::refuse_schema_after(conn);
    #[cfg(test)]
    let looked = if conn
        .path()
        .is_some_and(|path| failing_looks::contains(std::path::Path::new(path)))
    {
        Err(rusqlite::Error::InvalidQuery)
    } else {
        looked
    };
    // The change is noted once, so a look that fails leaves the schema
    // unchecked: the database ends as it does for a hit.
    match looked {
        Ok(Some(index)) => Err(anyhow::Error::new(index)),
        Ok(None) => Ok(()),
        Err(error) => Err(anyhow::Error::new(error)
            .context(SchemaNotChecked)
            .context("look at the schema after the statement")),
    }
}

/// The look at the schema after a statement failed, so what the statement
/// left in it is not known. The database does not take another statement.
#[derive(Debug, thiserror::Error)]
#[error("the schema could not be checked after the statement")]
pub(super) struct SchemaNotChecked;

/// The databases, by file, whose look at the schema fails, for a test of
/// what the database does then.
#[cfg(test)]
pub(super) mod failing_looks {
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};

    static FILES: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

    /// SQLite names the file by its real path, which differs from the one a
    /// test made where a directory is a link, as `/var` is on macOS.
    fn real(file: &Path) -> PathBuf {
        std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())
    }

    pub(crate) fn fail_for(file: &Path) {
        FILES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(HashSet::new)
            .insert(real(file));
    }

    pub(super) fn contains(file: &Path) -> bool {
        FILES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|files| files.contains(&real(file)))
    }
}

pub(super) fn query_map_on<T>(
    conn: &Connection,
    sql: &str,
    params: &[SqlValue],
    bounds: Option<&StatementBounds>,
    mut f: impl FnMut(&SqlRow) -> Result<T>,
) -> Result<Vec<T>> {
    let (expanded_sql, flat_params) =
        expand_params(sql, params).context("expand the SQL parameters")?;
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = flat_params
        .iter()
        .map(|v| v as &dyn rusqlite::types::ToSql)
        .collect();
    let mut stmt = torchsnap_gadget_sql::statement::prepare_one(conn, &expanded_sql)
        .context("prepare SQL query")?;

    // The mapper runs as the loop below pulls each row, so it sees what the
    // rows before it have already taken.
    let collected = std::cell::Cell::new(0usize);
    let rows = stmt
        .query_map(param_refs.as_slice(), |row| {
            let room = bounds.map(|bounds| ResultRoom {
                cap: bounds.max_result_bytes,
                left: bounds.max_result_bytes.saturating_sub(collected.get()),
            });
            materialize_row(row, room)
        })
        .context("execute SQL query")?;

    let mut result = Vec::new();
    for row in rows {
        let sql_row = row.context("read result row")?;
        if let Some(bounds) = bounds {
            collected.set(collected.get().saturating_add(sql_row.size_in_bytes()));
            if collected.get() > bounds.max_result_bytes {
                anyhow::bail!(
                    "the result is larger than {} bytes",
                    bounds.max_result_bytes
                );
            }
        }
        result.push(f(&sql_row)?);
    }
    refuse_a_schema_with_an_internal_index(conn)?;
    Ok(result)
}

/// Sets each limit of `limits` on `conn` and returns what it was, to put
/// back with [`restore_limits`]. A limit that fails to set puts back the
/// ones set before it.
fn set_limits(conn: &Connection, limits: &[(Limit, i32)]) -> Result<Vec<(Limit, i32)>> {
    let mut previous = Vec::with_capacity(limits.len());
    for &(limit, value) in limits {
        match conn.set_limit(limit, value) {
            Ok(old) => previous.push((limit, old)),
            Err(e) => {
                restore_limits(conn, &previous);
                return Err(e).with_context(|| format!("set {limit:?}"));
            }
        }
    }
    Ok(previous)
}

fn restore_limits(conn: &Connection, previous: &[(Limit, i32)]) {
    for &(limit, value) in previous.iter().rev() {
        crate::best_effort::discard(
            conn.set_limit(limit, value),
            "restoring a limit to a value the connection had cannot fail",
        );
    }
}

/// Instructions between two looks at the clock while a bounded statement
/// runs. SQLite counts virtual machine instructions, so the check costs
/// one clock read per this many of them.
const PROGRESS_INTERVAL: std::ffi::c_int = 1000;

/// The limits of a bounded statement as they sit on a connection, with
/// what to put back. It borrows nothing, so a caller that needs `&mut` to
/// the connection in between (the migrations) can still hold it.
struct InstalledBounds {
    previous_limits: Vec<(Limit, i32)>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    abort: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    clock: Option<std::sync::Arc<ClockSlot>>,
}

impl InstalledBounds {
    /// Put `bounds` on `conn`. The cut of `guest` stops the statement like
    /// the abort flag of `bounds` but is not reported as a turn-off: the
    /// worker of a gadget's database sets it for a statement its caller
    /// gave up.
    fn install(
        conn: &Connection,
        bounds: &StatementBounds,
        guest: Option<GuestStatement<'_>>,
    ) -> Result<Self> {
        let previous_limits = set_limits(conn, &limits::value_limits(bounds.max_result_bytes))?;
        let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let deadline = bounds.deadline;
        let flag = std::sync::Arc::clone(&interrupted);
        let abort = bounds.abort.clone();
        let watched = abort.clone();
        let cut = guest.map(|guest| std::sync::Arc::clone(guest.cut));
        let clock = guest.map(|guest| std::sync::Arc::clone(guest.clock));
        if let Some(slot) = &clock {
            slot.set(Some(StatementClock {
                deadline,
                stops: abort.iter().chain(cut.iter()).cloned().collect(),
                interrupted: std::sync::Arc::clone(&interrupted),
            }));
        }
        let installed = conn.progress_handler(
            PROGRESS_INTERVAL,
            Some(move || {
                let raised = |flag: &Option<std::sync::Arc<std::sync::atomic::AtomicBool>>| {
                    flag.as_ref()
                        .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst))
                };
                let past =
                    raised(&watched) || raised(&cut) || std::time::Instant::now() >= deadline;
                if past {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                past
            }),
        );
        let this = Self {
            previous_limits,
            interrupted,
            abort,
            clock,
        };
        if let Err(e) = installed {
            this.remove(conn);
            return Err(e).context("install the statement deadline");
        }
        Ok(this)
    }

    /// Put the connection's limits back and take the deadline off.
    fn remove(&self, conn: &Connection) {
        if let Some(slot) = &self.clock {
            slot.set(None);
        }
        crate::best_effort::discard(
            conn.progress_handler(PROGRESS_INTERVAL, None::<fn() -> bool>),
            "a connection that cannot clear its handler fails the next call anyway",
        );
        restore_limits(conn, &self.previous_limits);
    }

    /// Names the deadline as the cause when the statement failed
    /// because it passed.
    fn report<T>(&self, result: Result<T>) -> Result<T> {
        result.map_err(|e| {
            let aborted = self
                .abort
                .as_ref()
                .is_some_and(|abort| abort.load(std::sync::atomic::Ordering::SeqCst));
            if aborted {
                e.context("the statement was stopped because the gadget was turned off")
            } else if self.interrupted.load(std::sync::atomic::Ordering::Relaxed) {
                e.context("the statement ran past the call's time limit")
            } else {
                e
            }
        })
    }
}

/// [`InstalledBounds`] for the length of one statement on a connection
/// that stays borrowed meanwhile, with the limits on the size of the
/// statement itself. Migrations do not get those: a migration that seeds a
/// table may compile larger than any statement a call sends.
pub(super) struct BoundsGuard<'conn> {
    conn: &'conn Connection,
    installed: InstalledBounds,
    previous_limits: Vec<(Limit, i32)>,
}

impl<'conn> BoundsGuard<'conn> {
    pub(super) fn install(
        conn: &'conn Connection,
        bounds: &StatementBounds,
        guest: Option<GuestStatement<'_>>,
    ) -> Result<Self> {
        let installed = InstalledBounds::install(conn, bounds, guest)?;
        let previous_limits = match set_limits(conn, &limits::STATEMENT_SIZE_LIMITS) {
            Ok(previous) => previous,
            Err(e) => {
                installed.remove(conn);
                return Err(e);
            }
        };
        Ok(Self {
            conn,
            installed,
            previous_limits,
        })
    }

    pub(super) fn report<T>(&self, result: Result<T>) -> Result<T> {
        self.installed.report(result)
    }
}

impl Drop for BoundsGuard<'_> {
    fn drop(&mut self) {
        restore_limits(self.conn, &self.previous_limits);
        self.installed.remove(self.conn);
    }
}

// =========================================================
// List Parameter Expansion
// =========================================================

/// Expand `SqlValue::List` parameters into individual placeholders.
///
/// Walks through the SQL string looking for `?` placeholders in
/// lockstep with `params`. When a param is a `List`:
///
/// - The single `?` is replaced with `?, ?, ...` (one per element).
/// - The list elements are flattened into the output param vector.
/// - An empty list expands to a single `NULL` to avoid the SQL
///   syntax error from `IN ()`.
///
/// Non-list params pass through unchanged. If no `List` params are
/// present, the SQL string is returned as-is (no allocation).
fn expand_params(sql: &str, params: &[SqlValue]) -> Result<(String, Vec<SqlValue>), ParamError> {
    // Fast path: skip allocation when no List params exist.
    let has_list = params.iter().any(|p| matches!(p, SqlValue::List(_)));
    if !has_list {
        return Ok((sql.to_string(), params.to_vec()));
    }

    let mut expanded_sql = String::with_capacity(sql.len() + 32);
    let mut flat_params = Vec::with_capacity(params.len());
    let mut param_iter = params.iter();

    // Walk the SQL character by character, replacing each `?` with
    // the appropriate expansion for the corresponding parameter.
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        // Skip over string literals so we don't mistake a `?`
        // inside a quoted value for a placeholder.
        if ch == '\'' {
            expanded_sql.push(ch);
            for inner in chars.by_ref() {
                expanded_sql.push(inner);
                if inner == '\'' {
                    break;
                }
            }
            continue;
        }

        if ch == '?' {
            let param = param_iter.next().ok_or(ParamError::TooFewParams)?;

            match param {
                SqlValue::List(items) if items.is_empty() => {
                    expanded_sql.push_str("NULL");
                    // No values added to flat_params — NULL is literal SQL.
                }
                SqlValue::List(items) => {
                    for (i, item) in items.iter().enumerate() {
                        if matches!(item, SqlValue::List(_)) {
                            return Err(ParamError::NestedList);
                        }
                        if i > 0 {
                            expanded_sql.push_str(", ");
                        }
                        expanded_sql.push('?');
                        flat_params.push(item.clone());
                    }
                }
                other => {
                    expanded_sql.push('?');
                    flat_params.push(other.clone());
                }
            }
        } else {
            expanded_sql.push(ch);
        }
    }

    Ok((expanded_sql, flat_params))
}

/// Parameters that cannot be bound to the statement they came with.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum ParamError {
    #[error("the SQL has more `?` placeholders than parameters")]
    TooFewParams,
    #[error("a List parameter cannot hold another List")]
    NestedList,
}

// =========================================================
// Connection Configuration
// =========================================================

/// Apply performance and correctness pragmas to a fresh
/// connection.
///
/// - `journal_mode = wal`: concurrent readers don't block
///   the writer.
/// - `busy_timeout = 5000`: wait up to 5s on lock contention
///   instead of failing immediately.
/// - `synchronous = normal`: safe with WAL, faster than `full`.
/// - `foreign_keys = on`: enforce REFERENCES constraints
///   (off by default in SQLite).
/// - `cache_size = -2000`: 2 MB page cache (negative =
///   kibibytes).
fn configure_connection(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "wal")
        .context("set journal_mode")?;
    conn.pragma_update(None, "busy_timeout", 5000)
        .context("set busy_timeout")?;
    conn.pragma_update(None, "synchronous", "normal")
        .context("set synchronous")?;
    conn.pragma_update(None, "foreign_keys", "on")
        .context("set foreign_keys")?;
    conn.pragma_update(None, "cache_size", -2000)
        .context("set cache_size")?;
    Ok(())
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_migrate_insert_query() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("test.sqlite3");

        let storage = SqlStorage::open(
            db_path,
            &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
        )
        .expect("open database");

        let affected = storage
            .execute(
                "INSERT INTO items (name) VALUES (?1)",
                &[SqlValue::from("hello")],
            )
            .expect("insert row");
        assert_eq!(affected, 1);

        let names: Vec<String> = storage
            .query_map("SELECT name FROM items", &[], |row| row.get(0))
            .expect("query rows");
        assert_eq!(names, vec!["hello".to_string()]);

        // Querying for a non-existent row should yield an empty result set.
        let missing: Vec<String> = storage
            .query_map(
                "SELECT name FROM items WHERE id = ?1",
                &[SqlValue::from(999i64)],
                |row| row.get(0),
            )
            .expect("query missing row");
        assert!(missing.is_empty());
    }

    #[test]
    fn optional_columns() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("test.sqlite3");

        let storage = SqlStorage::open(
            db_path,
            &["CREATE TABLE data (id INTEGER PRIMARY KEY, value TEXT);"],
        )
        .expect("open database");

        storage
            .execute(
                "INSERT INTO data (id, value) VALUES (?1, ?2)",
                &[SqlValue::from(1i64), SqlValue::from("present")],
            )
            .expect("insert with value");

        storage
            .execute(
                "INSERT INTO data (id, value) VALUES (?1, ?2)",
                &[SqlValue::from(2i64), SqlValue::Null],
            )
            .expect("insert with null");

        let results: Vec<(i64, Option<String>)> = storage
            .query_map("SELECT id, value FROM data ORDER BY id", &[], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .expect("query");

        assert_eq!(results, vec![(1, Some("present".to_string())), (2, None),]);
    }

    #[test]
    fn more_placeholders_than_params_is_an_error_not_a_panic() {
        let error = expand_params("SELECT ?, ?", &[SqlValue::List(vec![SqlValue::from(1i64)])])
            .expect_err("one parameter for two placeholders");

        assert_eq!(
            error.to_string(),
            "the SQL has more `?` placeholders than parameters"
        );
    }

    #[test]
    fn a_list_inside_a_list_is_an_error_not_a_panic() {
        let error = expand_params(
            "SELECT ?",
            &[SqlValue::List(vec![SqlValue::List(vec![SqlValue::from(
                1i64,
            )])])],
        )
        .expect_err("nested list");

        assert_eq!(
            error.to_string(),
            "a List parameter cannot hold another List"
        );
    }

    #[test]
    fn a_statement_with_too_few_params_fails_with_the_cause() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage =
            SqlStorage::open(dir.path().join("t.sqlite3"), &["CREATE TABLE t (a);"]).expect("open");

        let error = storage
            .execute(
                "INSERT INTO t VALUES (?), (?)",
                &[SqlValue::List(vec![SqlValue::from(1i64)])],
            )
            .expect_err("too few parameters");

        assert_eq!(
            format!("{error:#}"),
            "expand the SQL parameters: the SQL has more `?` placeholders than parameters"
        );
    }

    #[test]
    fn expand_params_no_lists() {
        let (sql, params) = expand_params(
            "SELECT * FROM t WHERE a = ? AND b = ?",
            &[SqlValue::from(1i64), SqlValue::from("x")],
        )
        .expect("expands");
        assert_eq!(sql, "SELECT * FROM t WHERE a = ? AND b = ?");
        assert_eq!(params.len(), 2);
    }

    #[test]
    fn expand_params_with_list() {
        let (sql, params) = expand_params(
            "SELECT * FROM t WHERE a = ? AND b IN (?)",
            &[
                SqlValue::from("x"),
                SqlValue::List(vec![
                    SqlValue::from(1i64),
                    SqlValue::from(2i64),
                    SqlValue::from(3i64),
                ]),
            ],
        )
        .expect("expands");
        assert_eq!(sql, "SELECT * FROM t WHERE a = ? AND b IN (?, ?, ?)");
        assert_eq!(params.len(), 4);
    }

    #[test]
    fn expand_params_empty_list() {
        let (sql, _params) =
            expand_params("SELECT * FROM t WHERE a IN (?)", &[SqlValue::List(vec![])])
                .expect("expands");
        assert_eq!(sql, "SELECT * FROM t WHERE a IN (NULL)");
    }

    #[test]
    fn list_query_map() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("test.sqlite3");

        let storage = SqlStorage::open(
            db_path,
            &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
        )
        .expect("open database");

        for name in &["alpha", "beta", "gamma", "delta"] {
            storage
                .execute(
                    "INSERT INTO items (name) VALUES (?)",
                    &[SqlValue::from(*name)],
                )
                .expect("insert");
        }

        let names: Vec<String> = storage
            .query_map(
                "SELECT name FROM items WHERE name IN (?) ORDER BY name",
                &[SqlValue::List(vec![
                    SqlValue::from("alpha"),
                    SqlValue::from("gamma"),
                ])],
                |row| row.get(0),
            )
            .expect("query with list");

        assert_eq!(names, vec!["alpha", "gamma"]);
    }

    fn items_storage(dir: &tempfile::TempDir) -> SqlStorage {
        SqlStorage::open(
            dir.path().join("test.sqlite3"),
            &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
        )
        .expect("open database")
    }

    fn item_names(storage: &SqlStorage) -> Vec<String> {
        storage
            .query_map("SELECT name FROM items ORDER BY name", &[], |row| {
                row.get(0)
            })
            .expect("query")
    }

    fn insert(tx: &SqlTransaction<'_>, name: &str) -> Result<usize> {
        tx.execute(
            "INSERT INTO items (name) VALUES (?)",
            &[SqlValue::from(name)],
        )
    }

    #[test]
    fn transaction_commit() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        storage
            .transaction(|tx| {
                insert(tx, "one")?;
                insert(tx, "two")?;
                Ok(())
            })
            .expect("transaction commit");

        assert_eq!(item_names(&storage), vec!["one", "two"]);
    }

    #[test]
    fn transaction_rollback() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        // Insert one row outside the transaction so we can verify
        // it survives the rollback.
        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from("before")],
            )
            .expect("insert before");

        let result: anyhow::Result<()> = storage.transaction(|tx| {
            insert(tx, "inside")?;
            anyhow::bail!("intentional failure");
        });
        assert!(result.is_err());

        // Only the row inserted before the transaction should remain.
        assert_eq!(item_names(&storage), vec!["before"]);
    }

    #[test]
    fn transaction_returns_value() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let count = storage
            .transaction(|tx| {
                insert(tx, "a")?;
                insert(tx, "b")?;
                let rows: Vec<String> =
                    tx.query_map("SELECT name FROM items", &[], |row| row.get(0))?;
                Ok(rows.len())
            })
            .expect("transaction with return value");

        assert_eq!(count, 2);
    }

    #[test]
    fn consecutive_transactions_each_commit() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        for i in 0..5 {
            storage
                .transaction(|tx| insert(tx, &format!("item_{i}")))
                .expect("sequential transaction");
        }

        assert_eq!(
            item_names(&storage),
            vec!["item_0", "item_1", "item_2", "item_3", "item_4"]
        );
    }

    #[test]
    fn a_transaction_holds_the_connection_until_it_ends() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        storage
            .transaction(|_tx| {
                assert!(
                    storage.conn.try_lock().is_err(),
                    "another thread could run statements inside this transaction"
                );
                Ok(())
            })
            .expect("transaction commits");
    }

    #[test]
    fn a_panic_in_a_transaction_rolls_back_and_leaves_the_storage_usable() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            storage.transaction(|tx| -> Result<()> {
                insert(tx, "inside")?;
                panic!("closure fails");
            })
        }));
        assert!(outcome.is_err());

        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from("after")],
            )
            .expect("storage works after the panic");
        assert_eq!(item_names(&storage), vec!["after"]);
    }

    #[test]
    fn statements_from_another_thread_wait_for_the_transaction_and_survive_its_rollback() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = std::sync::Arc::new(items_storage(&dir));
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();

        let other = {
            let storage = std::sync::Arc::clone(&storage);
            std::thread::spawn(move || {
                go_rx.recv().expect("the transaction signals");
                storage
                    .execute(
                        "INSERT INTO items (name) VALUES (?)",
                        &[SqlValue::from("other thread")],
                    )
                    .expect("insert from the other thread");
            })
        };

        let result: Result<()> = storage.transaction(|tx| {
            insert(tx, "transaction")?;
            go_tx.send(()).expect("the other thread listens");
            anyhow::bail!("roll back");
        });
        assert!(result.is_err());
        other.join().expect("the other thread finishes");

        assert_eq!(item_names(&storage), vec!["other thread"]);
    }

    // =========================================================
    // A transaction a caller left open
    // =========================================================

    #[test]
    fn a_transaction_left_open_is_rolled_back_and_the_next_begin_works() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        storage.execute("BEGIN", &[]).expect("begin");
        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from("left open")],
            )
            .expect("insert inside the transaction");

        let rolled_back = storage
            .rollback_open_transaction()
            .expect("the rollback runs");

        assert!(rolled_back, "a transaction was open");
        assert_eq!(item_names(&storage), Vec::<String>::new());
        storage
            .execute("BEGIN", &[])
            .expect("the connection is outside any transaction");
    }

    #[test]
    fn without_an_open_transaction_the_rollback_changes_nothing() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from("committed")],
            )
            .expect("insert");

        let rolled_back = storage
            .rollback_open_transaction()
            .expect("nothing to roll back is no error");

        assert!(!rolled_back, "no transaction was open");
        assert_eq!(item_names(&storage), vec!["committed"]);
    }

    // =========================================================
    // Connection confinement
    //
    // Every statement below would reach a file other than the
    // storage's own database if SQLite ran it.
    // =========================================================

    /// The full anyhow chain, since the outer context
    /// (`execute SQL statement`) hides SQLite's message.
    fn error_chain(err: &anyhow::Error) -> String {
        format!("{err:#}")
    }

    /// A denial reaches the caller as `SQLITE_AUTH`. Its message
    /// varies: "not authorized" for a denied statement, the
    /// generic "authorization denied" when the denied attach is
    /// the one `VACUUM` runs internally.
    fn assert_denied_err(err: &anyhow::Error) {
        let code = err
            .chain()
            .find_map(|cause| cause.downcast_ref::<rusqlite::Error>())
            .and_then(rusqlite::Error::sqlite_error_code);
        assert_eq!(
            code,
            Some(rusqlite::ErrorCode::AuthorizationForStatementDenied),
            "unexpected error: {err:#}"
        );
    }

    fn assert_denied(result: Result<usize>) {
        assert_denied_err(&result.expect_err("SQLite runs the statement"));
    }

    #[test]
    fn attach_of_a_literal_path_is_denied_and_creates_no_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other = dir.path().join("other.sqlite3");

        assert_denied(storage.execute(
            &format!("ATTACH DATABASE '{}' AS other", other.display()),
            &[],
        ));
        assert!(!other.exists());
    }

    #[test]
    fn attach_of_a_bound_path_is_denied_and_creates_no_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other = dir.path().join("other.sqlite3");

        assert_denied(storage.execute(
            "ATTACH DATABASE ? AS other",
            &[SqlValue::from(other.display().to_string())],
        ));
        assert!(!other.exists());
    }

    #[test]
    fn attach_of_a_computed_path_is_denied_and_creates_no_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other = dir.path().join("other.sqlite3");

        assert_denied(storage.execute(
            &format!(
                "ATTACH DATABASE '{}/' || 'other.sqlite3' AS other",
                dir.path().display()
            ),
            &[],
        ));
        assert!(!other.exists());
    }

    #[test]
    fn attach_through_a_query_is_denied_and_leaves_the_other_database_alone() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other_dir = tempfile::tempdir().expect("create second temp dir");
        let other = items_storage(&other_dir);
        other
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from("kept")],
            )
            .expect("insert into the other database");
        let other_path = other_dir.path().join("test.sqlite3");

        let err = storage
            .query_map(
                &format!("ATTACH DATABASE '{}' AS other", other_path.display()),
                &[],
                |_| Ok(()),
            )
            .expect_err("SQLite runs the statement");
        assert_denied_err(&err);
        assert_eq!(item_names(&other), vec!["kept"]);
    }

    #[test]
    fn detach_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_denied(storage.execute("DETACH DATABASE other", &[]));
    }

    #[test]
    fn detach_of_a_bound_name_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_denied(storage.execute("DETACH DATABASE ?", &[SqlValue::from("other")]));
    }

    #[test]
    fn vacuum_into_is_denied_and_creates_no_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let copy = dir.path().join("copy.sqlite3");

        assert_denied(storage.execute(&format!("VACUUM INTO '{}'", copy.display()), &[]));
        assert!(!copy.exists());
    }

    #[test]
    fn vacuum_into_a_non_utf8_uri_is_denied_and_creates_no_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let copy = dir.path().join("copy.sqlite3");

        // The invalid byte sits in a URI query parameter, so the file
        // name itself stays valid UTF-8 and the file system accepts it.
        // rusqlite cannot hand the filename to the authorizer as a
        // `&str` and fails, which SQLite counts as a denial.
        assert_denied(storage.execute(
            &format!(
                "VACUUM INTO 'file:{}?x=' || CAST(X'ff' AS TEXT)",
                copy.display()
            ),
            &[],
        ));
        assert!(!copy.exists());
    }

    #[test]
    fn plain_vacuum_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_denied(storage.execute("VACUUM", &[]));
    }

    #[test]
    fn attach_limit_stops_attach_without_the_authorizer() {
        use rusqlite::hooks::{AuthContext, Authorization};

        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other = dir.path().join("other.sqlite3");

        let conn = storage.connection();
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("remove the authorizer");
        let err = execute_on(
            &conn,
            &format!("ATTACH DATABASE '{}' AS other", other.display()),
            &[],
        )
        .expect_err("SQLite runs the statement");
        assert!(
            error_chain(&err).contains("too many attached databases - max 0"),
            "unexpected error: {err:#}"
        );
        assert!(!other.exists());
    }

    #[test]
    fn a_migration_that_attaches_fails_open_and_creates_no_file() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let other = dir.path().join("other.sqlite3");

        let result = SqlStorage::open(
            dir.path().join("test.sqlite3"),
            &[&format!("ATTACH DATABASE '{}' AS other;", other.display())],
        );
        let err = match result {
            Ok(_) => panic!("the migration ran"),
            Err(err) => err,
        };
        assert_denied_err(&err);
        assert!(!other.exists());
    }

    #[test]
    fn a_denied_statement_inside_a_transaction_leaves_it_usable() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other = dir.path().join("other.sqlite3");

        storage
            .transaction(|tx| {
                insert(tx, "before")?;
                assert_denied(tx.execute(
                    &format!("ATTACH DATABASE '{}' AS other", other.display()),
                    &[],
                ));
                insert(tx, "after")?;
                Ok(())
            })
            .expect("transaction commits");

        assert_eq!(item_names(&storage), vec!["after", "before"]);
    }

    #[test]
    fn a_denied_statement_leaves_the_storage_usable() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let other = dir.path().join("other.sqlite3");

        assert_denied(storage.execute(
            &format!("ATTACH DATABASE '{}' AS other", other.display()),
            &[],
        ));
        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from("after")],
            )
            .expect("insert after the denied statement");
        assert_eq!(item_names(&storage), vec!["after"]);
    }

    #[test]
    fn load_extension_is_unavailable() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let result = storage.query_map(
            &format!(
                "SELECT load_extension('{}')",
                dir.path().join("extension").display()
            ),
            &[],
            |_| Ok(()),
        );
        assert!(result.is_err());
    }

    // =========================================================
    // Process-wide pragmas
    //
    // These pragmas change SQLite state shared by every connection
    // in the process. The values are harmless should a test run
    // without the confinement: 1 TiB heap limits and the test's
    // own temporary directory.
    // =========================================================

    /// Pragmas that set a value also return rows, so they go
    /// through `query_map`.
    fn assert_query_denied(storage: &SqlStorage, sql: &str) {
        let err = storage
            .query_map(sql, &[], |_| Ok(()))
            .expect_err("SQLite runs the statement");
        assert_denied_err(&err);
    }

    const ONE_TIB: u64 = 1 << 40;

    #[test]
    fn temp_store_directory_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(
            &storage,
            &format!("PRAGMA temp_store_directory = '{}'", dir.path().display()),
        );
    }

    #[test]
    fn data_store_directory_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(
            &storage,
            &format!("PRAGMA data_store_directory = '{}'", dir.path().display()),
        );
    }

    #[test]
    fn soft_heap_limit_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(&storage, &format!("PRAGMA soft_heap_limit = {ONE_TIB}"));
    }

    #[test]
    fn hard_heap_limit_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(&storage, &format!("PRAGMA hard_heap_limit = {ONE_TIB}"));
    }

    #[test]
    fn reading_a_process_wide_pragma_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(&storage, "PRAGMA hard_heap_limit");
    }

    #[test]
    fn reading_a_process_wide_pragma_through_its_table_function_is_denied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(&storage, "SELECT * FROM pragma_hard_heap_limit");
    }

    #[test]
    fn pragma_names_match_case_insensitively() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        assert_query_denied(
            &storage,
            &format!("PRAGMA TEMP_STORE_DIRECTORY = '{}'", dir.path().display()),
        );
    }

    #[test]
    fn other_pragmas_still_work() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        storage
            .execute("PRAGMA user_version = 7", &[])
            .expect("set user_version");
        let version: Vec<i64> = storage
            .query_map("PRAGMA user_version", &[], |row| row.get(0))
            .expect("read user_version");
        assert_eq!(version, vec![7]);

        let mode: Vec<String> = storage
            .query_map("PRAGMA journal_mode", &[], |row| row.get(0))
            .expect("read journal_mode");
        assert_eq!(mode, vec!["wal"]);
    }

    // =========================================================
    // Defensive mode
    //
    // SQLite's own code parses the database inside the host
    // process, so gadget SQL must not hand-write the structures
    // it parses.
    // =========================================================

    #[test]
    fn writable_schema_edits_are_refused() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        storage
            .execute("PRAGMA writable_schema = ON", &[])
            .expect("the pragma itself is accepted");
        let err = storage
            .execute(
                "UPDATE sqlite_schema SET sql = sql WHERE name = 'items'",
                &[],
            )
            .expect_err("SQLite edits the schema table");
        assert!(
            error_chain(&err).contains("may not be modified"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn fts_shadow_tables_cannot_be_written() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = SqlStorage::open(
            dir.path().join("test.sqlite3"),
            &["CREATE VIRTUAL TABLE notes USING fts4(body);"],
        )
        .expect("open database");
        storage
            .execute(
                "INSERT INTO notes (body) VALUES (?)",
                &[SqlValue::from("hello")],
            )
            .expect("writing the index itself works");

        let err = storage
            .execute(
                "INSERT INTO notes_segdir VALUES (9, 9, 0, 0, 0, X'00')",
                &[],
            )
            .expect_err("SQLite writes the shadow table");
        assert!(
            error_chain(&err).contains("may not be modified"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn journal_mode_off_is_ignored() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let mode: Vec<String> = storage
            .query_map("PRAGMA journal_mode = OFF", &[], |row| row.get(0))
            .expect("set journal_mode");
        assert_eq!(mode, vec!["wal"]);
    }

    // =========================================================
    // Bounded statements
    // =========================================================

    const ENDLESS_COUNT: &str =
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";

    fn bounds_in(ms: u64, max_result_bytes: usize) -> StatementBounds {
        StatementBounds {
            deadline: std::time::Instant::now() + std::time::Duration::from_millis(ms),
            max_result_bytes,
            abort: None,
        }
    }

    /// Runs `call` on its own thread and fails the test when it does not
    /// answer within ten seconds, so a statement that never ends cannot
    /// hang the suite.
    fn within_ten_seconds<T: Send + 'static>(call: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::best_effort::discard(
                sender.send(call()),
                "the test gave up waiting and dropped the receiver",
            );
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the statement ran past every bound")
    }

    #[test]
    fn a_statement_that_never_ends_stops_at_the_deadline() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let result = within_ten_seconds(move || {
            storage.query_map_bounded(ENDLESS_COUNT, &[], &bounds_in(200, 1 << 20), |_| Ok(()))
        });

        let err = result.expect_err("the count never finishes");
        assert!(
            error_chain(&err).contains("ran past the call's time limit"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn a_statement_stops_at_once_when_its_abort_flag_is_set() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let abort = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let bounds = StatementBounds {
            abort: Some(abort),
            ..bounds_in(5_000, 1 << 20)
        };
        let started = std::time::Instant::now();

        let result = within_ten_seconds(move || {
            storage.query_map_bounded(ENDLESS_COUNT, &[], &bounds, |_| Ok(()))
        });

        let err = result.expect_err("the flag was set before the statement started");
        assert!(
            error_chain(&err).contains("stopped because the gadget was turned off"),
            "unexpected error: {err:#}"
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn an_execute_that_never_ends_stops_at_the_deadline() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let result = within_ten_seconds(move || {
            storage.execute_bounded(
                "INSERT INTO items (name) WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT 'n' || x FROM c",
                &[],
                &bounds_in(200, 1 << 20),
            )
        });

        let err = result.expect_err("the insert never finishes");
        assert!(
            error_chain(&err).contains("ran past the call's time limit"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn an_interrupted_statement_leaves_no_deadline_on_the_connection() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let expired = StatementBounds {
            deadline: std::time::Instant::now(),
            max_result_bytes: 1 << 20,
            abort: None,
        };
        let counted = within_ten_seconds(move || {
            storage
                .query_map_bounded(ENDLESS_COUNT, &[], &expired, |_| Ok(()))
                .expect_err("the deadline has passed");

            storage.query_map(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 200000) \
                 SELECT count(*) FROM c",
                &[],
                |row| row.get::<i64>(0),
            )
        })
        .expect("an unbounded statement is not interrupted");
        assert_eq!(counted, vec![200_000]);
    }

    #[test]
    fn a_result_over_the_cap_stops_the_query() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let result = within_ten_seconds(move || {
            storage.query_map_bounded(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 2000000) \
                 SELECT x FROM c",
                &[],
                &bounds_in(8_000, 64 * 1024),
                |_| Ok(()),
            )
        });

        let err = result.expect_err("the rows are over the cap");
        assert!(
            error_chain(&err).contains("larger than 65536 bytes"),
            "unexpected error: {err:#}"
        );
    }

    /// A row is refused before its columns are copied, however many
    /// columns share it: the value limit alone would let 100 columns of
    /// 1 MB each through.
    #[test]
    fn a_wide_row_is_refused_before_it_is_copied() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let columns = vec!["randomblob(1000000)"; 100].join(", ");
        let conn = storage.connection();

        let materialized = conn
            .query_row(&format!("SELECT {columns}"), [], |row| {
                Ok(materialize_row(
                    row,
                    Some(ResultRoom {
                        cap: 16 * 1024 * 1024,
                        left: 16 * 1024 * 1024,
                    }),
                )
                .map(|_| ()))
            })
            .expect("the row is produced");

        let error = materialized.expect_err("100 MB in one row is past 16 MiB");
        assert!(
            error.to_string().contains("larger than 16777216 bytes"),
            "{error}"
        );
    }

    /// The cap is shared by all rows: a row is measured against what the
    /// rows before it left, not against the whole cap.
    #[test]
    fn a_row_is_refused_against_what_the_earlier_rows_left_of_the_cap() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let conn = storage.connection();
        let cap = 16 * 1024 * 1024;

        let materialized = conn
            .query_row("SELECT randomblob(15000000)", [], |row| {
                Ok(materialize_row(
                    row,
                    Some(ResultRoom {
                        cap,
                        left: 1024 * 1024,
                    }),
                )
                .map(|_| ()))
            })
            .expect("the row is produced");

        let error = materialized.expect_err("15 MB do not fit into 1 MiB that is left");
        assert!(
            error.to_string().contains("larger than 16777216 bytes"),
            "{error}"
        );
    }

    #[test]
    fn a_row_within_the_cap_is_materialized() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let conn = storage.connection();

        let row = conn
            .query_row("SELECT 1, 'two', randomblob(10)", [], |row| {
                materialize_row(
                    row,
                    Some(ResultRoom {
                        cap: 1024,
                        left: 1024,
                    }),
                )
            })
            .expect("a small row fits");

        assert_eq!(row.columns.len(), 3);
    }

    /// The cap is SQLite's own default and the most its build allows, so
    /// a host statement cannot tell it was restored; the limits beside it
    /// show that.
    #[test]
    fn a_gadget_statement_holds_2000_columns_and_refuses_more() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let select = |columns: usize| format!("SELECT {}", vec!["1"; columns].join(", "));

        let rows = storage
            .query_map_bounded(&select(2_000), &[], &bounds_in(8_000, 1 << 20), |_| Ok(()))
            .expect("2 000 columns fit");
        let err = storage
            .query_map_bounded(&select(2_001), &[], &bounds_in(8_000, 1 << 20), |_| Ok(()))
            .expect_err("2 001 columns are over the limit");

        assert_eq!(rows.len(), 1);
        assert!(
            error_chain(&err).contains("too many columns"),
            "unexpected error: {err:#}"
        );
    }

    /// A variadic call does as much work as its arguments, so a gadget's
    /// statement gets fewer of them than SQLite allows.
    #[test]
    fn a_statement_with_too_many_function_arguments_is_refused_and_the_limit_is_restored() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let call = |arguments: usize| format!("SELECT max({})", vec!["1"; arguments].join(", "));

        storage
            .query_map_bounded(&call(127), &[], &bounds_in(8_000, 1 << 20), |_| Ok(()))
            .expect("127 arguments are allowed");
        let err = storage
            .query_map_bounded(&call(128), &[], &bounds_in(8_000, 1 << 20), |_| Ok(()))
            .expect_err("128 arguments are over the limit");
        assert!(
            error_chain(&err).contains("too many arguments on function max"),
            "unexpected error: {err:#}"
        );

        let rows: Vec<()> = storage
            .query_map(&call(200), &[], |_| Ok(()))
            .expect("the host's own statements keep the default limit");
        assert_eq!(rows.len(), 1);
    }

    /// The instructions of one statement bound what a statement without a
    /// loop can do before anything looks at the clock.
    #[test]
    fn a_statement_with_too_many_instructions_is_refused_and_the_limit_is_restored() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        let cases = (0..13_000)
            .map(|i| format!("WHEN {i} THEN {i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let sql = format!("SELECT CASE length(?) {cases} END");
        let param = [SqlValue::from("x")];

        let err = storage
            .query_map_bounded(&sql, &param, &bounds_in(8_000, 1 << 20), |_| Ok(()))
            .expect_err("the program is over the limit");
        assert!(
            error_chain(&err).contains("out of memory"),
            "unexpected error: {err:#}"
        );

        let rows: Vec<()> = storage
            .query_map(&sql, &param, |_| Ok(()))
            .expect("the host's own statements keep the default limit");
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn a_migration_that_never_ends_stops_at_the_deadline() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("migrated.sqlite3");
        let migration = "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                         (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;";

        let result = within_ten_seconds(move || {
            SqlStorage::open_bounded(path, &[migration], &bounds_in(200, 1 << 20)).map(|_| ())
        });

        let err = result.expect_err("the migration never finishes");
        assert!(
            error_chain(&err).contains("ran past the call's time limit"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn a_migration_within_the_deadline_runs_and_leaves_the_connection_unbounded() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("migrated.sqlite3");

        let storage = SqlStorage::open_bounded(
            path,
            &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
            &bounds_in(8_000, 1 << 20),
        )
        .expect("a quick migration runs");

        let sizes: Vec<i64> = storage
            .query_map("SELECT length(zeroblob(2000000))", &[], |row| row.get(0))
            .expect("the limits of the migration are lifted");
        assert_eq!(sizes, vec![2_000_000]);
    }

    /// An integer takes as much room in a row as any value, so a result of
    /// integers only is no smaller than its cells.
    #[test]
    fn many_small_rows_count_with_the_room_their_cells_take() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let err = storage
            .query_map_bounded(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 1500) \
                 SELECT x FROM c",
                &[],
                &bounds_in(8_000, 64 * 1024),
                |_| Ok(()),
            )
            .expect_err("1500 rows of one integer take more than 64 KiB in memory");

        assert!(
            error_chain(&err).contains("larger than 65536 bytes"),
            "unexpected error: {err:#}"
        );
    }

    /// The value limit applies to what a gadget reads as well: a value the
    /// host stored above it cannot be read back through a bounded statement.
    #[test]
    fn a_stored_value_over_the_cap_cannot_be_read_by_a_bounded_statement() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);
        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::Text("n".repeat(2_000_000))],
            )
            .expect("the host stores a 2 MB value");

        let err = storage
            .query_map_bounded(
                "SELECT name FROM items",
                &[],
                &bounds_in(8_000, 1 << 20),
                |_| Ok(()),
            )
            .expect_err("the value is over the cap");

        assert!(
            error_chain(&err).contains("too big"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn a_result_under_the_cap_is_returned_whole() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let rows: Vec<i64> = storage
            .query_map_bounded(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 1000) \
                 SELECT x FROM c",
                &[],
                &bounds_in(8_000, 64 * 1024),
                |row| row.get(0),
            )
            .expect("the rows fit");

        assert_eq!(rows.len(), 1000);
    }

    #[test]
    fn a_value_over_the_cap_is_refused_and_the_limit_is_lifted_afterwards() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let storage = items_storage(&dir);

        let err = storage
            .query_map_bounded(
                "SELECT zeroblob(2000000)",
                &[],
                &bounds_in(8_000, 1 << 20),
                |_| Ok(()),
            )
            .expect_err("the value is over the length limit");
        assert!(
            error_chain(&err).contains("too big"),
            "unexpected error: {err:#}"
        );

        let sizes: Vec<i64> = storage
            .query_map("SELECT length(zeroblob(2000000))", &[], |row| row.get(0))
            .expect("the host's own statements keep the default limit");
        assert_eq!(sizes, vec![2_000_000]);
    }

    // =========================================================
    // Directories, limits and handlers that cannot be set
    // =========================================================

    #[test]
    fn a_database_in_a_directory_that_does_not_exist_yet_creates_it() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir
            .path()
            .join("gadgets")
            .join("clock")
            .join("storage.sqlite3");

        SqlStorage::open(
            db_path.clone(),
            &["CREATE TABLE items (id INTEGER PRIMARY KEY);"],
        )
        .expect("open database");

        assert!(db_path.is_file());
    }

    #[test]
    fn a_database_below_a_file_fails_to_create_its_directory() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "a file").expect("write the file");

        let error = open_confined(&blocker.join("storage.sqlite3"))
            .expect_err("a file has no directory below it");

        assert!(
            error_chain(&error).starts_with("create database directory"),
            "{error:#}"
        );
    }

    #[test]
    fn a_limit_that_fails_to_set_puts_back_the_ones_set_before_it() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let conn = open_confined(&dir.path().join("storage.sqlite3")).expect("open");
        let length = conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read");
        let columns = conn.limit(Limit::SQLITE_LIMIT_COLUMN).expect("read");

        let error = set_limits(
            &conn,
            &[
                (Limit::SQLITE_LIMIT_LENGTH, 1000),
                (Limit::SQLITE_LIMIT_COLUMN, 10),
                (Limit::SQLITE_LIMIT_FUNCTION_ARG, -1),
            ],
        )
        .expect_err("a negative limit is refused");

        assert!(
            error_chain(&error).starts_with("set SQLITE_LIMIT_FUNCTION_ARG"),
            "{error:#}"
        );
        assert_eq!(
            conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read"),
            length
        );
        assert_eq!(
            conn.limit(Limit::SQLITE_LIMIT_COLUMN).expect("read"),
            columns
        );
    }

    /// SQLite refuses a handler on a connection that is not owned, which
    /// is what a handle the caller only borrows is.
    #[test]
    fn a_deadline_that_cannot_be_installed_leaves_the_connection_as_it_was() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let owned = open_confined(&dir.path().join("storage.sqlite3")).expect("open");
        // SAFETY: `owned` outlives the borrowed connection, which closes
        // nothing.
        let borrowed = unsafe { Connection::from_handle(owned.handle()) }.expect("borrow");
        let length = owned.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read");
        let cut = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let clock = std::sync::Arc::new(ClockSlot::default());

        let error = InstalledBounds::install(
            &borrowed,
            &bounds_in(10_000, 4096),
            Some(GuestStatement {
                cut: &cut,
                clock: &clock,
            }),
        )
        .err()
        .expect("the handler cannot be installed");

        assert!(
            error_chain(&error).starts_with("install the statement deadline"),
            "{error:#}"
        );
        assert_eq!(
            owned.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read"),
            length
        );
        assert!(clock.current().is_none(), "the clock was cleared again");
    }

    /// An empty path has no parent to create. SQLite reads it as a private
    /// temporary database, which the confinement then applies to like any.
    #[test]
    fn a_path_without_a_parent_opens_a_private_temporary_database() {
        let conn = open_confined(std::path::Path::new("")).expect("open the temporary database");

        let one: i64 = conn
            .query_row("SELECT 1", [], |row| row.get(0))
            .expect("read from it");

        assert_eq!(one, 1);
    }
}
