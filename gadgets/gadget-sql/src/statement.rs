// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The one statement of a gadget's call
//
// A call sends one statement. rusqlite's `Connection::prepare` refuses a
// text with a second one by preparing the rest of the text with itself,
// which checks the rest after that in turn: one stack frame, holding a
// prepared statement, per statement of the text. 100 000 statements of
// `SELECT(1);` fit the 1 MiB limit of a call's SQL and overflow a thread's
// stack, which aborts the process. Here the first statement and at most
// the one after it are prepared, one after the other.
//
// A gadget's SQL may not name SQLite's internal functions for `ALTER
// TABLE`. SQLite resolves the expression of `ALTER TABLE ... ADD CHECK`
// in the gadget's own statement, where the connection's replacement of
// such a function (`overrides.rs`) passes SQLite's check for internal
// functions, and then pastes the expression's text into the nested parse
// that checks the existing rows, where SQLite's own function runs with the
// gadget's arguments; `sqlite_drop_column` indexes the connection's
// schemas with its first argument unchecked.
// =========================================================

use std::ffi::CString;

use rusqlite::fallible_iterator::FallibleIterator as _;
use rusqlite::{Batch, Connection, Statement, ffi};

use crate::overrides::ALTER_FUNCTIONS;

/// Prepares `sql` as one statement on `conn`. `None` for a text without a
/// statement, only whitespace, comments and semicolons, whose run fails as
/// [`no_statement`] says. Fails with rusqlite's
/// `MultipleStatement` when a second statement follows it, with its
/// `NulError` when `sql` holds a NUL byte, where SQLite would end the text
/// and drop the rest unseen, and with an authorization failure when `sql`
/// names one of SQLite's internal functions for `ALTER TABLE`.
pub fn prepare_one<'conn>(
    conn: &'conn Connection,
    sql: &str,
) -> rusqlite::Result<Option<Statement<'conn>>> {
    if let Some(at) = sql.find('\0') {
        // Only the text up to the NUL is copied to name its position.
        let nul = CString::new(&sql[..=at]).expect_err("the text ends in a NUL byte");
        return Err(rusqlite::Error::NulError(nul));
    }
    if let Some(function) = alter_function_named(sql) {
        return Err(rusqlite::Error::SqliteFailure(
            ffi::Error::new(ffi::SQLITE_AUTH),
            Some(format!(
                "a gadget's SQL may not name SQLite's internal function {function}"
            )),
        ));
    }
    crate::internal_index::forget_recorded();
    let mut batch = Batch::new(conn, sql);
    let Some(first) = batch.next()? else {
        return Ok(None);
    };
    let second = batch.next()?;
    // An index on an internal table of a full-text table, in either of the
    // statements SQLite prepared.
    if let Some(index) = crate::internal_index::refuse_recorded(conn)? {
        return Err(rusqlite::Error::SqliteFailure(
            ffi::Error::new(ffi::SQLITE_AUTH),
            Some(index.to_string()),
        ));
    }
    if second.is_some() {
        return Err(rusqlite::Error::MultipleStatement);
    }
    Ok(Some(first))
}

/// How a call fails whose text holds no statement.
pub struct NoStatement {
    /// The step at which a query fails: it takes its parameters when it
    /// executes and finds no statement to run when it reads the first row.
    /// A call that only executes has one step.
    pub query_step: &'static str,
    pub error: rusqlite::Error,
}

/// The failure of a call that sends `parameters` parameters with a text
/// without a statement: the parameters are counted first, against none, and
/// without any, running no statement is a misuse of SQLite's API.
pub fn no_statement(parameters: usize) -> NoStatement {
    if parameters > 0 {
        NoStatement {
            query_step: "execute SQL query",
            error: rusqlite::Error::InvalidParameterCount(parameters, 0),
        }
    } else {
        NoStatement {
            query_step: "read result row",
            error: rusqlite::Error::SqliteFailure(
                ffi::Error::new(ffi::SQLITE_MISUSE),
                Some("bad parameter or other API misuse".to_owned()),
            ),
        }
    }
}

/// The first of SQLite's internal functions for `ALTER TABLE` that `sql`
/// names. A name counts where it stands alone, with no identifier
/// character of SQLite next to it: a function's name cannot continue into
/// one, and quotes, brackets, whitespace and comments cannot be part of
/// it. SQLite reads a name without escapes and folds only ASCII case, so
/// a call spelled any way it accepts is found, and so is the name in a
/// string or a comment, which costs a gadget nothing.
pub fn alter_function_named(sql: &str) -> Option<&'static str> {
    const PREFIX: &[u8] = b"sqlite_";
    let bytes = sql.as_bytes();
    (0..bytes.len())
        .filter(|&at| {
            bytes[at..].len() >= PREFIX.len()
                && bytes[at..at + PREFIX.len()].eq_ignore_ascii_case(PREFIX)
                && !at
                    .checked_sub(1)
                    .is_some_and(|before| is_identifier_byte(bytes[before]))
        })
        .find_map(|at| {
            ALTER_FUNCTIONS.iter().copied().find(|name| {
                let end = at + name.len();
                bytes
                    .get(at..end)
                    .is_some_and(|word| word.eq_ignore_ascii_case(name.as_bytes()))
                    && !bytes.get(end).copied().is_some_and(is_identifier_byte)
            })
        })
}

/// A gadget's database whose schema names one of SQLite's internal
/// functions for `ALTER TABLE`. An older host let a gadget write one into a
/// default, a CHECK or a generated column, where its replacement passed for
/// an ordinary function; the nested parse of `ADD CHECK` or `SET NOT NULL`
/// that reads such a column runs SQLite's own function with the schema's
/// arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaNamesAlterFunction {
    pub function: &'static str,
}

impl std::fmt::Display for SchemaNamesAlterFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the gadget's database names SQLite's internal function {} in its schema, which a \
             gadget's SQL may not name",
            self.function
        )
    }
}

impl std::error::Error for SchemaNamesAlterFunction {}

/// The first of SQLite's internal functions for `ALTER TABLE` that the
/// schema of `conn`'s main database names. The host reads it right after it
/// opens a gadget's database, before the gadget's rules are on the
/// connection.
pub fn schema_alter_function(conn: &Connection) -> rusqlite::Result<Option<&'static str>> {
    let mut statement = conn.prepare("SELECT sql FROM main.sqlite_schema WHERE sql IS NOT NULL")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let sql: String = row.get(0)?;
        if let Some(function) = alter_function_named(&sql) {
            return Ok(Some(function));
        }
    }
    Ok(None)
}

/// SQLite's identifier characters: ASCII letters and digits, `_`, `$` and
/// every byte of a character past ASCII (`IdChar` in its tokenizer).
fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

#[cfg(test)]
mod tests;
