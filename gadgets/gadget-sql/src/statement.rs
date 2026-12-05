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
// =========================================================

use rusqlite::fallible_iterator::FallibleIterator as _;
use rusqlite::{Batch, Connection, Statement};

/// Prepares `sql` as one statement on `conn`, or fails with rusqlite's
/// `MultipleStatement` when a second statement follows it.
pub fn prepare_one<'conn>(
    conn: &'conn Connection,
    sql: &str,
) -> rusqlite::Result<Statement<'conn>> {
    let mut batch = Batch::new(conn, sql);
    let Some(first) = batch.next()? else {
        // Whitespace and comments only: no statement, as rusqlite prepares
        // an empty text.
        return conn.prepare("");
    };
    if batch.next()?.is_some() {
        return Err(rusqlite::Error::MultipleStatement);
    }
    Ok(first)
}

#[cfg(test)]
mod tests;
