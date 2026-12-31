// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A transaction of the gadget that SQLite rolled back itself when one of
//! its statements failed. `INSERT OR ROLLBACK` over a name that is taken
//! makes SQLite do that on every run; the size tests (`size/tests.rs`)
//! reach it with a full database.

use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_gadget_sql::failure::{SqlFailure, classify};

use super::{TransactionId, TransactionMode};
use crate::{DatabaseLimits, GuestDatabase, GuestSqlError, SqlValue, StatementBounds};

/// `plain` has no constraint, so SQLite keeps no statement journal for a
/// write into it and rolls back the whole transaction when the write is
/// interrupted.
const SCHEMA: &str = "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
                      CREATE TABLE plain (v);";

/// Fails on the name `a`, which the tests insert first, and makes SQLite
/// roll back the transaction.
const ROLLING_BACK: &str = "INSERT OR ROLLBACK INTO items (name) VALUES ('a')";

/// The note on the error of the statement whose failure ended the
/// transaction.
const NOTE: &str = "the statement failed and SQLite rolled the transaction back";

fn bounds_in(limit: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    }
}

fn bounds() -> StatementBounds {
    bounds_in(Duration::from_secs(10))
}

fn open_at(path: &std::path::Path) -> GuestDatabase {
    GuestDatabase::open(
        path,
        vec![SCHEMA.to_owned()],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database")
}

fn open_in(dir: &tempfile::TempDir) -> GuestDatabase {
    open_at(&dir.path().join("storage.sqlite3"))
}

fn execute(database: &GuestDatabase, sql: &str) -> Result<usize, GuestSqlError> {
    database.execute(sql.to_owned(), vec![], bounds())
}

fn query(database: &GuestDatabase, sql: &str) -> Result<Vec<Vec<SqlValue>>, GuestSqlError> {
    database.query(sql.to_owned(), vec![], bounds())
}

fn insert(database: &GuestDatabase, name: &str) -> Result<usize, GuestSqlError> {
    database.execute(
        "INSERT INTO items (name) VALUES (?)".to_owned(),
        vec![SqlValue::from(name)],
        bounds(),
    )
}

fn names(database: &GuestDatabase) -> Vec<String> {
    query(database, "SELECT name FROM items ORDER BY name")
        .expect("read the names")
        .into_iter()
        .map(|row| match row.as_slice() {
            [SqlValue::Text(name)] => name.clone(),
            other => panic!("a name is one text, not {other:?}"),
        })
        .collect()
}

fn begin(database: &GuestDatabase) -> TransactionId {
    database
        .begin(TransactionMode::Immediate, bounds())
        .expect("the transaction begins")
}

/// What the gadget reads: the case and the text, as the host gives them.
fn case_of(error: &GuestSqlError) -> Option<SqlFailure> {
    match error {
        GuestSqlError::Failed(error) => Some(classify(error.as_ref())),
        _ => None,
    }
}

/// Asserts that `error` refuses a call while SQLite's rollback of a
/// transaction begun with `BEGIN` is not ended.
fn assert_refused_until_rollback(error: &GuestSqlError) {
    assert!(
        matches!(case_of(error), Some(SqlFailure::InvalidStatement(_))),
        "{error:?}"
    );
    assert!(
        error.to_string().contains(
            "SQLite rolled the transaction back when an earlier statement failed: \
                     end it with ROLLBACK before running another statement",
        ),
        "{error}"
    );
}

/// The same refusal for a transaction the gadget holds as a resource.
fn assert_refused_until_its_rollback(error: &GuestSqlError) {
    assert!(
        matches!(case_of(error), Some(SqlFailure::InvalidStatement(_))),
        "{error:?}"
    );
    assert!(
        error.to_string().contains(
            "SQLite rolled the transaction back when an earlier statement failed: \
                     end it with its rollback before running another statement",
        ),
        "{error}"
    );
}

/// Asserts that `error` fails the commit of a transaction SQLite rolled
/// back.
fn assert_nothing_committed(error: &GuestSqlError) {
    assert!(
        matches!(case_of(error), Some(SqlFailure::InvalidStatement(_))),
        "{error:?}"
    );
    assert!(
        error.to_string().contains(
            "nothing was committed: SQLite rolled the transaction back \
                     when an earlier statement failed",
        ),
        "{error}"
    );
}

/// Begins a transaction with `BEGIN`, writes `a` in it and lets SQLite
/// roll it back, and returns the error of the failing write.
fn rolled_back_by_statement(database: &GuestDatabase) -> GuestSqlError {
    execute(database, "BEGIN").expect("begin");
    insert(database, "a").expect("the first write");
    execute(database, ROLLING_BACK).expect_err("the name is taken")
}

/// The same for a transaction the gadget holds as a resource.
fn rolled_back_resource(database: &GuestDatabase) -> (TransactionId, GuestSqlError) {
    let transaction = begin(database);
    insert(database, "a").expect("the first write");
    let error = execute(database, ROLLING_BACK).expect_err("the name is taken");
    (transaction, error)
}

// =========================================================
// A transaction begun with `BEGIN`
// =========================================================

#[test]
fn the_failing_statement_says_that_sqlite_rolled_the_transaction_back() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let error = rolled_back_by_statement(&database);

    assert!(
        matches!(case_of(&error), Some(SqlFailure::Constraint(_))),
        "the failure keeps its case: {error:?}"
    );
    assert!(error.to_string().contains(NOTE), "{error}");
    assert!(
        error.to_string().contains("UNIQUE constraint failed"),
        "SQLite's text stays: {error}"
    );
}

#[test]
fn every_call_is_refused_until_the_gadget_ends_the_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    rolled_back_by_statement(&database);

    let write = insert(&database, "b");
    let read = query(&database, "SELECT count(*) FROM items");
    let batch = database.execute_batch(
        "INSERT INTO items (name) VALUES (?)".to_owned(),
        vec![vec![SqlValue::from("c")]],
        bounds(),
    );
    let vacuum = database.vacuum(bounds());
    let transaction = database.begin(TransactionMode::Deferred, bounds());
    let savepoint = execute(&database, "SAVEPOINT s");
    let rewind = execute(&database, "ROLLBACK TO s");

    assert_refused_until_rollback(&write.expect_err("refused"));
    assert_refused_until_rollback(&read.expect_err("refused"));
    let batch = batch.expect_err("refused");
    assert_eq!(batch.row, None);
    assert_refused_until_rollback(&batch.error);
    assert_refused_until_rollback(&vacuum.expect_err("refused"));
    assert_refused_until_rollback(&transaction.expect_err("refused"));
    assert_refused_until_rollback(&savepoint.expect_err("refused"));
    // A rewind to a savepoint does not end the transaction.
    assert_refused_until_rollback(&rewind.expect_err("refused"));
    execute(&database, "ROLLBACK").expect("the gadget ends it");
    assert_eq!(names(&database), Vec::<String>::new(), "nothing landed");
}

#[test]
fn rollback_ends_the_transaction_and_the_next_statement_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    rolled_back_by_statement(&database);

    let rollback = execute(&database, "ROLLBACK");
    insert(&database, "b").expect("the next write runs");
    execute(&database, "BEGIN").expect("a new transaction begins");
    insert(&database, "c").expect("a write in it");
    execute(&database, "COMMIT").expect("and commits");

    assert!(matches!(rollback, Ok(0)), "{rollback:?}");
    assert_eq!(names(&database), ["b", "c"]);
}

#[test]
fn rollback_as_a_query_or_with_its_keyword_ends_the_transaction_too() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    rolled_back_by_statement(&database);
    let as_query = query(&database, "ROLLBACK");
    rolled_back_by_statement(&database);
    let with_keyword = execute(&database, "  rollback transaction; -- give up\n");

    assert!(
        matches!(&as_query, Ok(rows) if rows.is_empty()),
        "{as_query:?}"
    );
    assert!(matches!(with_keyword, Ok(0)), "{with_keyword:?}");
    insert(&database, "b").expect("the next write runs");
}

#[test]
fn commit_fails_with_the_explanation_and_ends_the_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    rolled_back_by_statement(&database);
    let commit = execute(&database, "COMMIT");
    insert(&database, "b").expect("the commit ended it");
    rolled_back_by_statement(&database);
    let end = execute(&database, "END TRANSACTION");
    insert(&database, "c").expect("the end ended it");

    assert_nothing_committed(&commit.expect_err("refused"));
    assert_nothing_committed(&end.expect_err("refused"));
    assert_eq!(names(&database), ["b", "c"]);
}

/// A plain `INSERT` over a taken name fails alone: SQLite keeps the
/// transaction, and the gadget goes on in it.
#[test]
fn a_statement_that_fails_alone_keeps_the_transaction_and_says_nothing_of_a_rollback() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "BEGIN").expect("begin");
    insert(&database, "a").expect("the first write");

    let failed = insert(&database, "a").expect_err("the name is taken");
    insert(&database, "b").expect("the transaction goes on");
    execute(&database, "COMMIT").expect("and commits");

    assert!(!failed.to_string().contains(NOTE), "{failed}");
    assert_eq!(names(&database), ["a", "b"]);
}

/// `COMMIT` and `ROLLBACK` without a transaction fail with SQLite's own
/// words, and the next statement runs.
#[test]
fn ending_a_transaction_that_was_never_begun_fails_as_before() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let commit = execute(&database, "COMMIT");
    let rollback = execute(&database, "ROLLBACK");
    insert(&database, "a").expect("the next write runs");

    assert!(
        matches!(&commit, Err(error)
            if error.to_string().contains("cannot commit - no transaction is active")
                && !error.to_string().contains(NOTE)),
        "{commit:?}"
    );
    assert!(
        matches!(&rollback, Err(error)
            if error.to_string().contains("cannot rollback - no transaction is active")
                && !error.to_string().contains(NOTE)),
        "{rollback:?}"
    );
}

#[test]
fn the_rollback_of_the_instance_end_clears_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    rolled_back_by_statement(&database);

    let rolled_back = database
        .rollback_open_transaction()
        .expect("the rollback runs");

    assert!(!rolled_back, "SQLite rolled it back, not the host");
    insert(&database, "b").expect("the next write runs");
}

#[test]
fn a_reopened_database_knows_nothing_of_the_rollback() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let path = dir.path().join("storage.sqlite3");
    let database = open_at(&path);
    rolled_back_by_statement(&database);
    drop(database);

    let reopened = open_at(&path);

    insert(&reopened, "b").expect("the write runs");
    assert_eq!(names(&reopened), ["b"]);
}

/// SQLite rolls back the whole transaction when it interrupts a write
/// that keeps no statement journal, here at the call's time limit.
#[test]
fn a_write_stopped_at_its_time_limit_is_treated_the_same() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "BEGIN").expect("begin");
    insert(&database, "a").expect("the first write");

    let stopped = database.execute(
        "INSERT INTO plain (v) \
         WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT x FROM c"
            .to_owned(),
        vec![],
        bounds_in(Duration::from_millis(100)),
    );
    let next = insert(&database, "b");

    assert!(
        matches!(&stopped, Err(GuestSqlError::Failed(error))
            if format!("{error:#}").contains("ran past the call's time limit")
                && format!("{error:#}").contains(NOTE)),
        "{stopped:?}"
    );
    assert_refused_until_rollback(&next.expect_err("refused"));
}

// =========================================================
// A transaction the gadget holds as a resource
// =========================================================

#[test]
fn the_failing_statement_in_a_transaction_resource_says_so_too() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let (_transaction, error) = rolled_back_resource(&database);

    assert!(
        matches!(case_of(&error), Some(SqlFailure::Constraint(_))),
        "{error:?}"
    );
    assert!(error.to_string().contains(NOTE), "{error}");
}

#[test]
fn a_transaction_resource_refuses_every_call_until_its_rollback() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (transaction, _) = rolled_back_resource(&database);

    let write = insert(&database, "b");
    let read = query(&database, "SELECT count(*) FROM items");
    let rollback_statement = execute(&database, "ROLLBACK");
    let another = database.begin(TransactionMode::Deferred, bounds());
    database
        .rollback(transaction, bounds())
        .expect("the handle's rollback ends it");
    insert(&database, "b").expect("the next write runs");

    assert_refused_until_its_rollback(&write.expect_err("refused"));
    assert_refused_until_its_rollback(&read.expect_err("refused"));
    assert_refused_until_its_rollback(&rollback_statement.expect_err("refused"));
    assert_refused_until_its_rollback(&another.expect_err("refused"));
    assert_eq!(names(&database), ["b"]);
}

#[test]
fn a_transaction_resource_s_commit_fails_with_the_explanation_and_ends_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (transaction, _) = rolled_back_resource(&database);

    let commit = database.commit(transaction, bounds());
    let again = database.rollback(transaction, bounds());
    insert(&database, "b").expect("the next write runs");

    assert_nothing_committed(&commit.expect_err("refused"));
    assert!(
        matches!(&again, Err(error) if error.to_string().contains("the transaction has ended")),
        "{again:?}"
    );
    assert_eq!(names(&database), ["b"]);
}

#[test]
fn dropping_a_transaction_resource_sqlite_rolled_back_ends_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (transaction, _) = rolled_back_resource(&database);

    let rolled_back = database.end_dropped(transaction).expect("the drop runs");

    assert!(!rolled_back, "SQLite rolled it back, not the host");
    insert(&database, "b").expect("the next write runs");
    let next = begin(&database);
    database.commit(next, bounds()).expect("a new one commits");
}

#[test]
fn the_instance_end_clears_a_transaction_resource_sqlite_rolled_back() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    rolled_back_resource(&database);

    let rolled_back = database
        .rollback_open_transaction()
        .expect("the rollback runs");

    assert!(!rolled_back);
    insert(&database, "b").expect("the next write runs");
}

#[test]
fn a_failing_batch_in_a_transaction_resource_that_sqlite_rolled_back_is_flagged() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    insert(&database, "a").expect("the first write");

    let batch = database.execute_batch(
        "INSERT OR ROLLBACK INTO items (name) VALUES (?)".to_owned(),
        vec![vec![SqlValue::from("b")], vec![SqlValue::from("a")]],
        bounds(),
    );
    let next = insert(&database, "c");

    assert!(
        matches!(&batch, Err(failure) if failure.row == Some(1)
            && failure.error.to_string().contains(NOTE)),
        "{batch:?}"
    );
    assert_refused_until_its_rollback(&next.expect_err("refused"));
    database
        .rollback(transaction, bounds())
        .expect("the handle's rollback ends it");
    assert_eq!(names(&database), Vec::<String>::new());
}
