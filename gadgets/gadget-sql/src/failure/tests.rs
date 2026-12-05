// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use anyhow::Context as _;
use rusqlite::Connection;

use super::{SqlFailure, cap_text, classify};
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

    // SQLite reports a statement past its instruction limit as out of
    // memory.
    let out_of_memory = rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_NOMEM),
        None,
    );
    assert_eq!(
        classify(anyhow::Error::new(out_of_memory).as_ref()),
        SqlFailure::TooLarge
    );
}

/// The text of a failure is no switch: a statement that raises the words
/// of the host's limit is still the failure its code says.
#[test]
fn a_message_that_repeats_the_hosts_limit_text_changes_nothing() {
    let raised = rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT),
        Some(TOO_LARGE.to_owned()),
    );
    let failure = classify(anyhow::Error::new(raised).as_ref());
    assert_eq!(failure, SqlFailure::Constraint(TOO_LARGE.to_owned()));
    let wrapped = anyhow::Error::new(rusqlite::Error::QueryReturnedNoRows).context(TOO_LARGE);
    assert!(matches!(classify(wrapped.as_ref()), SqlFailure::Other(_)));
}

#[test]
fn a_statement_that_returns_rows_to_an_execute_is_invalid() {
    let failure = classify(anyhow::Error::new(rusqlite::Error::ExecuteReturnedResults).as_ref());
    assert!(
        matches!(failure, SqlFailure::InvalidStatement(_)),
        "{failure:?}"
    );
}

#[test]
fn a_long_text_is_cut_in_the_middle_to_the_bound() {
    assert_eq!(cap_text("short".to_owned(), 4096), "short");
    let long = format!("start{}end", "x".repeat(10_000));
    let cut = cap_text(long.clone(), 4096);
    assert!(cut.len() <= 4096, "{}", cut.len());
    assert!(cut.starts_with("start"), "the head stays");
    assert!(
        cut.ends_with("end"),
        "the tail stays: SQLite's reason is last"
    );
    assert!(cut.contains("bytes left out"), "{cut}");
    // A cut never falls inside a character.
    let multibyte = "é".repeat(5_000);
    assert!(cap_text(multibyte, 4096).len() <= 4096);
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
