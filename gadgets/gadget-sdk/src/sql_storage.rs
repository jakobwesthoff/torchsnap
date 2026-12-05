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
//! Higher-level patterns (`derive(FromRow)`,
//! `transaction(|tx| …)`, named bind parameters) are left for
//! a future iteration once gadget authors actually motivate
//! them.

use std::fmt;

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

/// Why a statement or a connection failed. A statement the host had to give
/// up because it did not stop at its time limit, and a database that needed
/// more memory than a gadget may use, are no case of this: they end the call.
/// A statement that stopped at its time limit, an FTS5 rebuild that used up
/// its time and one stopped because the gadget is being turned off come back
/// as `Other` with the reason, and the call goes on. A text is cut to 4 KiB.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlError {
    /// The database has no room left: the disk is full, or the gadget's
    /// size bound is reached.
    Full,
    /// A value, a row or a result is longer than SQLite or the host
    /// allows, or the statement compiles to more instructions than a
    /// statement may.
    TooLarge,
    /// Another connection holds the database and the statement waited as
    /// long as it may.
    Busy,
    /// A constraint failed. The text names the call and gives SQLite's
    /// words, which name the constraint.
    Constraint(String),
    /// The statement does not parse, names what does not exist, is more
    /// than one statement, has the wrong number of parameters, goes past one
    /// of SQLite's limits on its shape (columns, function arguments,
    /// variables, the depth of an expression or of triggers), is a SELECT
    /// sent to `execute`, or is one the host does not run for a gadget.
    InvalidStatement(String),
    /// A failure no case above names, with its text.
    Other(String),
}

impl From<wit::SqlError> for SqlError {
    fn from(error: wit::SqlError) -> Self {
        match error {
            wit::SqlError::Full => Self::Full,
            wit::SqlError::TooLarge => Self::TooLarge,
            wit::SqlError::Busy => Self::Busy,
            wit::SqlError::Constraint(text) => Self::Constraint(text),
            wit::SqlError::InvalidStatement(text) => Self::InvalidStatement(text),
            wit::SqlError::Other(text) => Self::Other(text),
        }
    }
}

impl From<SqlError> for wit::SqlError {
    fn from(error: SqlError) -> Self {
        match error {
            SqlError::Full => Self::Full,
            SqlError::TooLarge => Self::TooLarge,
            SqlError::Busy => Self::Busy,
            SqlError::Constraint(text) => Self::Constraint(text),
            SqlError::InvalidStatement(text) => Self::InvalidStatement(text),
            SqlError::Other(text) => Self::Other(text),
        }
    }
}

impl fmt::Display for SqlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => f.write_str("the database is full"),
            Self::TooLarge => f.write_str(
                "the statement or its result is larger than a gadget's database may take",
            ),
            Self::Busy => f.write_str("the database is busy"),
            Self::Constraint(text) | Self::InvalidStatement(text) | Self::Other(text) => {
                f.write_str(text)
            }
        }
    }
}

impl std::error::Error for SqlError {}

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

    /// Rebuild the database without the free pages that deleted rows left,
    /// so the file shrinks. Run it from `update` or a task, not from
    /// `query.answer`; it fails inside an open transaction.
    pub fn vacuum(&self) -> Result<(), SqlError> {
        self.open()?.vacuum().map_err(Into::into)
    }
}

fn to_host(params: &[SqlValue]) -> Vec<wit::SqlValue> {
    params.iter().cloned().map(Into::into).collect()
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
mod tests {
    use super::*;

    #[test]
    fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
        let cases = [
            (wit::SqlError::Full, SqlError::Full),
            (wit::SqlError::TooLarge, SqlError::TooLarge),
            (wit::SqlError::Busy, SqlError::Busy),
            (
                wit::SqlError::Constraint("c".into()),
                SqlError::Constraint("c".into()),
            ),
            (
                wit::SqlError::InvalidStatement("i".into()),
                SqlError::InvalidStatement("i".into()),
            ),
            (
                wit::SqlError::Other("o".into()),
                SqlError::Other("o".into()),
            ),
        ];
        for (host, ours) in cases {
            assert_eq!(SqlError::from(host), ours.clone());
            assert_eq!(SqlError::from(wit::SqlError::from(ours.clone())), ours);
        }
    }

    #[test]
    fn a_value_converts_both_ways() {
        for value in [
            SqlValue::Null,
            SqlValue::Integer(7),
            SqlValue::Real(1.5),
            SqlValue::Text("t".into()),
            SqlValue::Blob(vec![1, 2]),
        ] {
            assert_eq!(SqlValue::from(wit::SqlValue::from(value.clone())), value);
        }
    }

    #[test]
    fn a_constraint_failure_is_a_constraint_error_that_names_it() {
        crate::testing::fakes();
        let db = connection();
        db.execute("CREATE TABLE t (a INTEGER NOT NULL)", &[])
            .expect("creates");

        let error = db
            .execute("INSERT INTO t VALUES (NULL)", &[])
            .expect_err("a NOT NULL column");

        assert!(
            matches!(&error, SqlError::Constraint(text) if text.contains("NOT NULL constraint failed: t.a")),
            "{error:?}"
        );
    }

    #[test]
    fn a_statement_that_does_not_parse_is_an_invalid_statement() {
        crate::testing::fakes();
        let error = connection()
            .query("SELEC 1", &[])
            .expect_err("no such verb");
        assert!(matches!(error, SqlError::InvalidStatement(_)), "{error:?}");
    }

    #[test]
    fn a_statement_over_the_instruction_cap_is_too_large() {
        crate::testing::fakes();
        let db = connection();
        db.execute("CREATE TABLE t (a TEXT)", &[]).expect("creates");
        let rows = vec!["('x')"; 9_000].join(",");

        let error = db
            .execute(&format!("INSERT INTO t VALUES {rows}"), &[])
            .expect_err("more instructions than a statement may have");

        assert_eq!(error, SqlError::TooLarge);
    }

    #[test]
    fn an_injected_busy_reaches_the_gadget_once() {
        let fakes = crate::testing::fakes();
        let db = connection();
        fakes.fail_next_sql(SqlError::Busy);

        assert_eq!(db.query("SELECT 1", &[]), Err(SqlError::Busy));
        assert_eq!(db.query("SELECT 1", &[]).expect("works again").len(), 1);
    }

    #[test]
    fn a_connection_the_host_refuses_comes_back_as_the_error_of_every_call() {
        let fakes = crate::testing::fakes();
        fakes.fail_connection(SqlError::Other("the gadget's database is not open".into()));

        let db = connection();

        let expected = SqlError::Other("the gadget's database is not open".into());
        assert_eq!(db.execute("SELECT 1", &[]), Err(expected.clone()));
        assert_eq!(db.query("SELECT 1", &[]), Err(expected.clone()));
        assert_eq!(db.vacuum(), Err(expected));
    }

    #[test]
    fn the_text_of_a_failure_is_cut_to_four_kib() {
        crate::testing::fakes();
        let statement = format!("SELEC {}", " ".repeat(900 * 1024));

        let error = connection()
            .query(&statement, &[])
            .expect_err("no such verb");

        let SqlError::InvalidStatement(text) = error else {
            panic!("an invalid statement, got {error:?}");
        };
        assert!(text.len() <= 4096, "{} bytes", text.len());
    }

    #[test]
    fn a_connection_that_could_not_open_fails_every_call_with_its_error() {
        let handle = SqlHandle {
            inner: Err(SqlError::Other("the gadget's database is not open".into())),
        };
        let expected = Err(SqlError::Other("the gadget's database is not open".into()));
        assert_eq!(handle.execute("SELECT 1", &[]), expected);
        assert_eq!(
            handle.query("SELECT 1", &[]),
            expected.clone().map(|_: u64| Vec::new())
        );
        assert_eq!(handle.vacuum(), expected.map(|_: u64| ()));
    }
}
