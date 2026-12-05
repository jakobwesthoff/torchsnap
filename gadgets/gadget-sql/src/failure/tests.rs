// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use anyhow::Context as _;
use rusqlite::Connection;

use super::{SqlFailure, classify};
use crate::limits::TOO_LARGE;

/// The failure of `sql` on `conn`, as a gadget's call would carry it.
fn failure_of(conn: &Connection, sql: &str) -> SqlFailure {
    let error = conn.execute_batch(sql).expect_err("the statement fails");
    classify(
        anyhow::Error::new(error)
            .context("execute SQL statement")
            .as_ref(),
    )
}

#[test]
fn a_constraint_failure_names_the_constraint() {
    let conn = Connection::open_in_memory().expect("opens");
    conn.execute_batch("CREATE TABLE t (a INTEGER UNIQUE); INSERT INTO t VALUES (1);")
        .expect("seeds");

    let failure = failure_of(&conn, "INSERT INTO t VALUES (1);");

    let SqlFailure::Constraint(text) = failure else {
        panic!("a constraint failure, got {failure:?}");
    };
    assert!(text.contains("UNIQUE constraint failed: t.a"), "{text}");
}

#[test]
fn a_full_database_is_full() {
    let conn = Connection::open_in_memory().expect("opens");
    conn.execute_batch("PRAGMA max_page_count = 8; CREATE TABLE t (a BLOB);")
        .expect("sets the cap");

    let failure = failure_of(
        &conn,
        "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 64) \
         INSERT INTO t SELECT zeroblob(4096) FROM c;",
    );

    assert_eq!(failure, SqlFailure::Full);
}

#[test]
fn a_database_held_by_another_connection_is_busy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("busy.sqlite3");
    let holder = Connection::open(&path).expect("opens");
    holder
        .execute_batch("CREATE TABLE t (a); BEGIN EXCLUSIVE;")
        .expect("holds the lock");
    let other = Connection::open(&path).expect("opens");
    other
        .busy_timeout(std::time::Duration::ZERO)
        .expect("no wait");

    let failure = failure_of(&other, "INSERT INTO t VALUES (1);");

    assert_eq!(failure, SqlFailure::Busy);
}

#[test]
fn a_statement_that_does_not_parse_or_is_refused_is_invalid() {
    let conn = Connection::open_in_memory().expect("opens");
    let failure = failure_of(&conn, "SELEC 1;");
    let SqlFailure::InvalidStatement(text) = failure else {
        panic!("an invalid statement, got {failure:?}");
    };
    assert!(text.contains("syntax error"), "{text}");

    for error in [
        rusqlite::Error::MultipleStatement,
        rusqlite::Error::InvalidParameterCount(1, 2),
    ] {
        assert!(matches!(
            classify(anyhow::Error::new(error).as_ref()),
            SqlFailure::InvalidStatement(_)
        ),);
    }
}

#[test]
fn a_value_or_statement_past_a_limit_is_too_large() {
    let conn = Connection::open_in_memory().expect("opens");
    conn.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 64)
        .expect("limits the length");
    let failure = failure_of(&conn, "SELECT zeroblob(1000000);");
    assert_eq!(failure, SqlFailure::TooLarge);

    // SQLite reports a statement past its instruction limit as out of memory
    // and the host names the limit in front of it.
    let out_of_memory = rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_NOMEM),
        None,
    );
    let error = anyhow::Error::new(out_of_memory).context(TOO_LARGE);
    assert_eq!(classify(error.as_ref()), SqlFailure::TooLarge);
}

#[test]
fn a_failure_no_case_names_is_other_with_its_text() {
    let error = anyhow::Error::new(rusqlite::Error::QueryReturnedNoRows).context("query");
    let SqlFailure::Other(text) = classify(error.as_ref()) else {
        panic!("other");
    };
    assert!(text.contains("query"), "{text}");
}

#[test]
fn the_chain_of_contexts_does_not_hide_the_code() {
    let conn = Connection::open_in_memory().expect("opens");
    conn.execute_batch("CREATE TABLE t (a INTEGER UNIQUE); INSERT INTO t VALUES (1);")
        .expect("seeds");
    let error = conn
        .execute_batch("INSERT INTO t VALUES (1);")
        .expect_err("fails");
    let error = anyhow::Error::new(error)
        .context("execute SQL statement")
        .context("execute");
    assert!(matches!(
        classify(error.as_ref()),
        SqlFailure::Constraint(_)
    ));
    // A context added later still leaves the code in reach.
    let wrapped = Err::<(), _>(error)
        .context("again")
        .expect_err("an error stays an error");
    assert!(matches!(
        classify(wrapped.as_ref()),
        SqlFailure::Constraint(_)
    ));
}
