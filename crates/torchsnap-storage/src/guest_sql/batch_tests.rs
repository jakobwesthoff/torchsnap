// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Batch statements and the transaction a gadget holds as a resource.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use torchsnap_gadget_sql::failure::{SqlFailure, classify};

use super::{BatchError, TransactionId, TransactionMode};
use crate::{DatabaseLimits, GuestDatabase, GuestSqlError, SqlValue, StatementBounds};

const ITEMS: &str = "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);";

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

fn open_in(dir: &tempfile::TempDir) -> GuestDatabase {
    GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database")
}

const INSERT: &str = "INSERT INTO items (name) VALUES (?)";

fn named(names: &[&str]) -> Vec<Vec<SqlValue>> {
    names
        .iter()
        .map(|name| vec![SqlValue::from(*name)])
        .collect()
}

fn batch(database: &GuestDatabase, names: &[&str]) -> Result<usize, BatchError> {
    database.execute_batch(INSERT.to_owned(), named(names), bounds())
}

fn count(database: &GuestDatabase) -> i64 {
    let rows = database
        .query("SELECT count(*) FROM items".to_owned(), vec![], bounds())
        .expect("count");
    match rows.as_slice() {
        [row] => match row.as_slice() {
            [SqlValue::Integer(count)] => *count,
            other => panic!("unexpected row {other:?}"),
        },
        other => panic!("unexpected rows {other:?}"),
    }
}

fn begin(database: &GuestDatabase) -> TransactionId {
    database
        .begin(TransactionMode::Immediate, bounds())
        .expect("the transaction begins")
}

fn execute(database: &GuestDatabase, sql: &str) -> Result<usize, GuestSqlError> {
    database.execute(sql.to_owned(), vec![], bounds())
}

fn invalid(error: &GuestSqlError) -> bool {
    match error {
        GuestSqlError::Failed(error) => {
            matches!(classify(error.as_ref()), SqlFailure::InvalidStatement(_))
        }
        _ => false,
    }
}

// =========================================================
// Batches
// =========================================================

#[test]
fn a_batch_runs_every_row_in_one_call() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let changed = batch(&database, &["a", "b", "c"]).expect("the batch runs");

    assert_eq!(changed, 3);
    assert_eq!(count(&database), 3);
}

#[test]
fn a_batch_of_no_rows_changes_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    assert_eq!(batch(&database, &[]).expect("the batch runs"), 0);
}

#[test]
fn a_failing_row_undoes_the_batch_and_names_its_index() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let failure =
        batch(&database, &["a", "b", "a", "d"]).expect_err("the third row repeats a name");

    assert_eq!(failure.row, Some(2));
    assert!(
        matches!(&failure.error, GuestSqlError::Failed(error)
            if matches!(classify(error.as_ref()), SqlFailure::Constraint(_))),
        "{failure:?}"
    );
    assert_eq!(count(&database), 0);
    // The implicit transaction is over: a transaction of the gadget's own begins.
    execute(&database, "BEGIN").expect("no transaction is left open");
}

#[test]
fn a_statement_that_is_no_dml_fails_before_any_row() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let failure = database
        .execute_batch("SELECT ?".to_owned(), named(&["a"]), bounds())
        .expect_err("a select is no batch statement");

    assert_eq!(failure.row, None);
    assert!(invalid(&failure.error), "{failure:?}");
}

#[test]
fn a_batch_joins_a_transaction_the_gadget_began_itself() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "BEGIN").expect("begin");

    let failure = batch(&database, &["a", "b", "a"]).expect_err("the third row repeats a name");

    assert_eq!(failure.row, Some(2));
    assert_eq!(
        count(&database),
        2,
        "the rows before the failing one stay in the transaction"
    );
    assert!(database.rollback_open_transaction().expect("rolls back"));
    assert_eq!(count(&database), 0);
}

#[test]
fn a_batch_stops_at_its_deadline_between_two_rows() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "INSERT INTO items (name) VALUES ('seed')").expect("seed");
    // SQLite looks at its progress handler every 1000 instructions, counted
    // across the rows of a prepared statement: here for the first time after
    // more than 50 rows. The deadline has to pass well before that, so that
    // only the look between two rows sees it. Hex-encoding four megabytes
    // takes about 15 ms a row on a four-core x86 machine, and an M4 Pro is
    // about twice as fast, so 100 ms are about 7 and 14 rows. Shorter rows
    // need a shorter deadline. No row matches, so nothing is written.
    let rows = vec![vec![SqlValue::Integer(4_000_000)]; 200];

    let failure = database
        .execute_batch(
            "UPDATE items SET name = 'x' WHERE id = 1 AND length(hex(randomblob(?))) < 0"
                .to_owned(),
            rows,
            bounds_in(Duration::from_millis(100)),
        )
        .expect_err("the deadline stops the batch");

    assert!(matches!(failure.row, Some(row) if row > 0), "{failure:?}");
    assert!(
        matches!(&failure.error, GuestSqlError::Failed(error)
            if format!("{error:#}").contains("past the call's time limit")
                && format!("{error:#}").contains("interrupted between two statements")),
        "{failure:?}"
    );
}

#[test]
fn a_batch_of_a_gadget_that_is_turned_off_stops_at_its_first_row() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let mut stopped = bounds();
    stopped.abort = Some(Arc::new(AtomicBool::new(true)));

    let failure = database
        .execute_batch(INSERT.to_owned(), named(&["a", "b"]), stopped)
        .expect_err("the abort stops the batch");

    assert_eq!(failure.row, Some(0));
    assert!(
        matches!(&failure.error, GuestSqlError::Failed(error)
            if format!("{error:#}").contains("turned off")),
        "{failure:?}"
    );
    assert_eq!(count(&database), 0);
}

// =========================================================
// Transactions
// =========================================================

#[test]
fn a_committed_transaction_keeps_its_rows() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let transaction = begin(&database);
    batch(&database, &["a", "b"]).expect("the batch joins the transaction");
    database.commit(transaction, bounds()).expect("commit");

    assert_eq!(count(&database), 2);
    execute(&database, "BEGIN").expect("the commit ended the transaction");
}

#[test]
fn a_rolled_back_transaction_keeps_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let transaction = begin(&database);
    batch(&database, &["a", "b"]).expect("the batch joins the transaction");
    database.rollback(transaction, bounds()).expect("rollback");

    assert_eq!(count(&database), 0);
}

#[test]
fn a_failing_batch_leaves_its_earlier_rows_to_the_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);

    let failure = batch(&database, &["a", "b", "a"]).expect_err("the third row repeats a name");

    assert_eq!(failure.row, Some(2));
    assert_eq!(count(&database), 2);
    database
        .commit(transaction, bounds())
        .expect("the gadget decides to keep them");
    assert_eq!(count(&database), 2);
}

#[test]
fn a_deferred_transaction_begins_like_an_immediate_one() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let transaction = database
        .begin(TransactionMode::Deferred, bounds())
        .expect("begin");
    batch(&database, &["a"]).expect("batch");
    database.commit(transaction, bounds()).expect("commit");

    assert_eq!(count(&database), 1);
}

#[test]
fn a_second_transaction_is_refused_while_one_is_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let _open = begin(&database);

    let refused = database
        .begin(TransactionMode::Deferred, bounds())
        .expect_err("one is open");

    assert!(invalid(&refused), "{refused:?}");
}

#[test]
fn a_transaction_is_refused_while_the_gadget_holds_one_of_its_own() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "BEGIN").expect("begin");

    let refused = database
        .begin(TransactionMode::Immediate, bounds())
        .expect_err("one is open");

    assert!(invalid(&refused), "{refused:?}");
}

#[test]
fn transaction_control_statements_are_refused_while_a_transaction_is_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);

    for sql in [
        "BEGIN",
        "COMMIT",
        "END",
        "ROLLBACK",
        "SAVEPOINT a",
        "RELEASE a",
    ] {
        let refused = execute(&database, sql).expect_err(sql);
        assert!(invalid(&refused), "{sql}: {refused:?}");
        let refused = database
            .query(sql.to_owned(), vec![], bounds())
            .expect_err(sql);
        assert!(invalid(&refused), "{sql}: {refused:?}");
    }

    // Ordinary statements pass, and the transaction is still the open one.
    batch(&database, &["a"]).expect("a batch passes");
    database
        .query("SELECT 1".to_owned(), vec![], bounds())
        .expect("a query passes");
    database.commit(transaction, bounds()).expect("commit");
    assert_eq!(count(&database), 1);
}

#[test]
fn transaction_control_passes_again_once_the_transaction_ended() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    database.rollback(transaction, bounds()).expect("rollback");

    execute(&database, "BEGIN").expect("begin");
    execute(&database, "ROLLBACK").expect("rollback");
}

#[test]
fn an_ended_transaction_cannot_end_again() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let first = begin(&database);
    database.commit(first, bounds()).expect("commit");

    let again = database.commit(first, bounds()).expect_err("it has ended");
    assert!(invalid(&again), "{again:?}");
    let again = database
        .rollback(first, bounds())
        .expect_err("it has ended");
    assert!(invalid(&again), "{again:?}");
}

#[test]
fn a_handle_of_an_ended_transaction_cannot_touch_the_next_one() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let first = begin(&database);
    database.commit(first, bounds()).expect("commit");
    let second = begin(&database);
    batch(&database, &["a"]).expect("batch");

    let refused = database
        .commit(first, bounds())
        .expect_err("the first has ended");
    assert!(invalid(&refused), "{refused:?}");
    assert!(
        !database.end_dropped(first).expect("the drop runs"),
        "dropping the first handle rolls nothing back"
    );

    database
        .commit(second, bounds())
        .expect("the second is intact");
    assert_eq!(count(&database), 1);
}

#[test]
fn dropping_a_transaction_rolls_it_back_at_once() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    batch(&database, &["a", "b"]).expect("batch");

    assert!(database.end_dropped(transaction).expect("the drop runs"));

    assert_eq!(count(&database), 0);
    execute(&database, "BEGIN").expect("the drop ended the transaction");
}

#[test]
fn dropping_an_ended_transaction_does_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    database.commit(transaction, bounds()).expect("commit");

    assert!(!database.end_dropped(transaction).expect("the drop runs"));
}

#[test]
fn the_instance_end_still_rolls_back_an_open_transaction_resource() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let _transaction = begin(&database);
    batch(&database, &["a"]).expect("batch");

    assert!(database.rollback_open_transaction().expect("rolls back"));

    assert_eq!(count(&database), 0);
    execute(&database, "BEGIN").expect("nothing is open any more");
}
