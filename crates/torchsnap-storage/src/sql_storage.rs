// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SQL Storage
//
// Lightweight wrapper around a single SQLite database with
// WAL-mode pragmas and schema migration support, for the host's
// own stores and the built-in gadgets. A WASM gadget's database
// is a `GuestDatabase`. This struct manages the connection,
// configuration, and migration lifecycle.
//
// The public API uses `SqlValue` and `SqlRow` instead of
// rusqlite types, so callers never depend on the underlying
// database driver.
//
// Every connection is confined to its own database file (see
// `torchsnap_gadget_sql::confine`).
// =========================================================

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, Transaction, TransactionBehavior};
use rusqlite_migration::{M, Migrations};

use super::file_storage::StorageKey;
use super::guest_sql::bounds::{SchemaLook, StatementBounds};
use torchsnap_base::console::{ThreadKey, ThreadKind};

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
/// `List` is never bound directly, [`expand_params`] flattens it before
/// rusqlite sees it. A `List` that reaches binding anyway fails the
/// statement with a conversion error instead of taking the thread down.
impl rusqlite::types::ToSql for SqlValue {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        use rusqlite::types::{ToSqlOutput, Value, ValueRef};
        match self {
            SqlValue::Null => Ok(ToSqlOutput::Owned(Value::Null)),
            SqlValue::Integer(i) => Ok(ToSqlOutput::Owned(Value::Integer(*i))),
            SqlValue::Real(f) => Ok(ToSqlOutput::Owned(Value::Real(*f))),
            // Bound by reference: a batch binds every value of every row,
            // and a copy of each text and blob is most of its cost.
            SqlValue::Text(s) => Ok(ToSqlOutput::Borrowed(ValueRef::Text(s.as_bytes()))),
            SqlValue::Blob(b) => Ok(ToSqlOutput::Borrowed(ValueRef::Blob(b))),
            SqlValue::List(_) => Err(rusqlite::Error::ToSqlConversionFailure(
                "List values must be expanded before binding".into(),
            )),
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
pub struct RowTooLarge(usize);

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
    ///
    /// The connection knows the SQL function `blake3(text)`, so a
    /// migration can turn a stored text into its [`StorageKey`]. A
    /// gadget's database does not have it.
    pub fn open(db_path: PathBuf, migrations: &[&str]) -> Result<Self> {
        let mut conn = open_confined(&db_path)?;
        register_blake3(&conn).context("register the SQL function blake3")?;
        run_migrations(&mut conn, &db_path, migrations)?;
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
        query_map_on(&self.connection(), sql, params, f)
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
        query_map_on(&self.tx, sql, params, f)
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
    torchsnap_base::best_effort::discard(
        super::guest_sql::alloc::ensure_installed(),
        "a gadget database refuses to open without it and says so",
    );
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).context("create database directory")?;
    }
    let mut conn =
        Connection::open(db_path).with_context(|| format!("open {}", db_path.display()))?;
    configure_connection(&conn).context("configure database connection")?;
    torchsnap_gadget_sql::confine::confine_connection(&mut conn)
        .context("confine database connection")?;
    Ok(conn)
}

/// A connection to `db_path` outside any storage, for a test that looks at
/// a database as another process would. The memory bound of gadget
/// databases is installed first, as the first open of SQLite in a process
/// must do.
#[cfg(any(test, feature = "test-support"))]
pub fn raw_connection(db_path: &std::path::Path) -> Connection {
    super::guest_sql::alloc::ensure_installed().expect("the memory bound installs");
    Connection::open(db_path).expect("open the database")
}

/// The text of the [`StorageKey`] of the argument, as `blake3(text)`.
fn register_blake3(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "blake3",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| Ok(StorageKey::new(&context.get::<String>(0)?).to_string()),
    )
}

/// Run the `migrations` of a host store that have not run yet, and log the
/// versions when some ran.
fn run_migrations(
    conn: &mut Connection,
    db_path: &std::path::Path,
    migrations: &[&str],
) -> Result<()> {
    let version = |conn: &Connection| {
        conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .context("read the database's user_version")
    };
    let from = version(conn)?;
    let migration_set: Vec<M<'_>> = migrations.iter().map(|sql| M::up(sql)).collect();
    Migrations::new(migration_set)
        .to_latest(conn)
        .context("run database migrations")?;
    let to = version(conn)?;
    if from != to {
        // The id is the file's stem, since a whole path may hold spaces,
        // which a thread id cannot.
        let stem = db_path.file_stem().unwrap_or_default().to_string_lossy();
        let thread = ThreadKey::new(ThreadKind::Migration, stem).to_string();
        log::info!(
            thread = thread.as_str();
            "migrated the database {} from version {from} to {to}",
            db_path.display()
        );
    }
    Ok(())
}

// =========================================================
// Statement execution
// =========================================================

pub(super) fn execute_on(conn: &Connection, sql: &str, params: &[SqlValue]) -> Result<usize> {
    execute_looking(
        conn,
        sql,
        params,
        torchsnap_gadget_sql::internal_index::refuse_schema_after,
    )
}

/// [`execute_on`] with the look at the schema that follows the statement
/// given.
pub(super) fn execute_looking(
    conn: &Connection,
    sql: &str,
    params: &[SqlValue],
    look: SchemaLook,
) -> Result<usize> {
    let (expanded_sql, flat_params) =
        expand_params(sql, params).context("expand the SQL parameters")?;
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = flat_params
        .iter()
        .map(|v| v as &dyn rusqlite::types::ToSql)
        .collect();
    let changed = torchsnap_gadget_sql::statement::prepare_one(conn, &expanded_sql)
        .and_then(|statement| {
            statement.ok_or_else(|| {
                torchsnap_gadget_sql::statement::no_statement(param_refs.len()).error
            })
        })
        .and_then(|mut statement| statement.execute(param_refs.as_slice()))
        .context("execute SQL statement")?;
    refuse_a_schema_with_an_internal_index(conn, look)?;
    Ok(changed)
}

/// After a gadget's statement that changed the schema: an index or a
/// trigger that sits on an internal table of a full-text table now, however
/// it got there, ends the statement with an error that the database takes
/// for its end (`GuestDatabase`). A statement of the host's own stores sees
/// no change here, since only a gadget's authorizer records one.
fn refuse_a_schema_with_an_internal_index(conn: &Connection, look: SchemaLook) -> Result<()> {
    let looked = look(conn);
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

fn query_map_on<T>(
    conn: &Connection,
    sql: &str,
    params: &[SqlValue],
    f: impl FnMut(&SqlRow) -> Result<T>,
) -> Result<Vec<T>> {
    query_map_looking(
        conn,
        sql,
        params,
        None,
        torchsnap_gadget_sql::internal_index::refuse_schema_after,
        f,
    )
}

/// [`query_map_on`] with the look at the schema that follows the query
/// given.
pub(super) fn query_map_looking<T>(
    conn: &Connection,
    sql: &str,
    params: &[SqlValue],
    bounds: Option<&StatementBounds>,
    look: SchemaLook,
    mut f: impl FnMut(&SqlRow) -> Result<T>,
) -> Result<Vec<T>> {
    let (expanded_sql, flat_params) =
        expand_params(sql, params).context("expand the SQL parameters")?;
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = flat_params
        .iter()
        .map(|v| v as &dyn rusqlite::types::ToSql)
        .collect();
    let Some(mut stmt) = torchsnap_gadget_sql::statement::prepare_one(conn, &expanded_sql)
        .context("prepare SQL query")?
    else {
        let failure = torchsnap_gadget_sql::statement::no_statement(param_refs.len());
        return Err(anyhow::Error::new(failure.error).context(failure.query_step));
    };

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
    refuse_a_schema_with_an_internal_index(conn, look)?;
    Ok(result)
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
/// present, the SQL and the params are borrowed, with no allocation.
fn expand_params<'a>(
    sql: &'a str,
    params: &'a [SqlValue],
) -> Result<(Cow<'a, str>, Cow<'a, [SqlValue]>), ParamError> {
    let has_list = params.iter().any(|p| matches!(p, SqlValue::List(_)));
    if !has_list {
        return Ok((Cow::Borrowed(sql), Cow::Borrowed(params)));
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

    Ok((Cow::Owned(expanded_sql), Cow::Owned(flat_params)))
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
#[path = "sql_storage_tests.rs"]
mod tests;
