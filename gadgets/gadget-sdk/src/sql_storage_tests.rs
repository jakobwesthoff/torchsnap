// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
    let cases = [
        (wit::SqlError::Full("f".into()), SqlError::Full("f".into())),
        (
            wit::SqlError::TooLarge("t".into()),
            SqlError::TooLarge("t".into()),
        ),
        (wit::SqlError::Busy("b".into()), SqlError::Busy("b".into())),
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

    assert!(
        matches!(&error, SqlError::TooLarge(text)
            if text.starts_with(&format!("execute: {}: ", torchsnap_gadget_sql::limits::TOO_LARGE))),
        "{error:?}"
    );
}

#[test]
fn an_injected_busy_reaches_the_gadget_once() {
    let fakes = crate::testing::fakes();
    let db = connection();
    fakes.fail_next_sql(SqlError::Busy("busy".into()));

    assert_eq!(
        db.query("SELECT 1", &[]),
        Err(SqlError::Busy("busy".into()))
    );
    assert_eq!(db.query("SELECT 1", &[]).expect("works again").len(), 1);
}

#[test]
fn an_injected_failure_after_some_calls_lets_exactly_those_calls_pass() {
    let fakes = crate::testing::fakes();
    let db = connection();
    fakes.fail_sql_after(2, SqlError::Busy("busy".into()));

    assert_eq!(db.query("SELECT 1", &[]).expect("first passes").len(), 1);
    assert_eq!(db.query("SELECT 1", &[]).expect("second passes").len(), 1);
    assert_eq!(
        db.query("SELECT 1", &[]),
        Err(SqlError::Busy("busy".into()))
    );
    assert_eq!(db.query("SELECT 1", &[]).expect("works again").len(), 1);
}

#[test]
fn an_injected_failure_after_no_calls_is_the_next_one() {
    let fakes = crate::testing::fakes();
    let db = connection();
    fakes.fail_sql_after(0, SqlError::Busy("busy".into()));

    assert_eq!(
        db.query("SELECT 1", &[]),
        Err(SqlError::Busy("busy".into()))
    );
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

// =========================================================
// Batches
// =========================================================

fn items() -> SqlHandle {
    crate::testing::fakes();
    items_in(connection())
}

fn items_in(db: SqlHandle) -> SqlHandle {
    db.execute(
        "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, payload BLOB)",
        &[],
    )
    .expect("creates");
    db
}

fn named(names: &[&str]) -> Vec<Vec<SqlValue>> {
    names
        .iter()
        .map(|name| vec![SqlValue::from(*name)])
        .collect()
}

fn count(db: &SqlHandle) -> i64 {
    db.query("SELECT count(*) FROM items", &[])
        .expect("counts")
        .first()
        .and_then(|row| row.integer(0))
        .expect("a count")
}

const INSERT_NAME: &str = "INSERT INTO items (name) VALUES (?)";

#[test]
fn a_batch_inserts_every_row_and_counts_the_changes() {
    let db = items();

    let changed = db
        .execute_batch(INSERT_NAME, &named(&["a", "b", "c"]))
        .expect("the batch runs");

    assert_eq!(changed, 3);
    assert_eq!(count(&db), 3);
}

#[test]
fn a_failing_row_names_its_index_and_undoes_the_batch() {
    let db = items();

    let failure = db
        .execute_batch(INSERT_NAME, &named(&["a", "b", "a", "d"]))
        .expect_err("the third row repeats a name");

    assert_eq!(failure.row, Some(2));
    assert!(
        matches!(failure.error, SqlError::Constraint(_)),
        "{failure:?}"
    );
    assert_eq!(count(&db), 0);
}

#[test]
fn a_statement_a_batch_does_not_run_fails_before_any_row() {
    let db = items();

    for sql in [
        "SELECT ?",
        "BEGIN",
        "CREATE TABLE x (a)",
        "WITH t AS (SELECT 1) INSERT INTO items (name) SELECT 'a'",
    ] {
        let failure = db.execute_batch(sql, &named(&["a"])).expect_err(sql);
        assert_eq!(failure.row, None, "{sql}");
        assert!(
            matches!(failure.error, SqlError::InvalidStatement(_)),
            "{sql}: {failure:?}"
        );
    }
}

#[test]
fn a_batch_without_rows_changes_nothing() {
    let db = items();

    assert_eq!(db.execute_batch(INSERT_NAME, &[]).expect("runs"), 0);
}

#[test]
fn a_batch_in_a_transaction_keeps_its_earlier_rows_for_the_gadget_to_decide() {
    let db = items();
    let transaction = db.begin(BeginMode::Immediate).expect("begins");

    let failure = transaction
        .execute_batch(INSERT_NAME, &named(&["a", "b", "a"]))
        .expect_err("the third row repeats a name");

    assert_eq!(failure.row, Some(2));
    transaction.commit().expect("the gadget keeps the two rows");
    assert_eq!(count(&db), 2);
}

// =========================================================
// Splitting a batch
// =========================================================

fn blob_rows(count: usize, bytes: usize) -> Vec<Vec<SqlValue>> {
    (0..count)
        .map(|index| {
            vec![
                SqlValue::from(format!("row {index}")),
                SqlValue::from(vec![0u8; bytes]),
            ]
        })
        .collect()
}

const INSERT_BLOB: &str = "INSERT INTO items (name, payload) VALUES (?, ?)";

#[test]
fn the_cost_of_a_row_counts_its_values_and_the_bytes_behind_them() {
    let row = vec![
        SqlValue::Null,
        SqlValue::Integer(1),
        SqlValue::Real(1.0),
        SqlValue::Text("abcd".into()),
        SqlValue::Blob(vec![0; 10]),
    ];

    let cost = row_cost(&row);

    assert_eq!(cost, ROW_COST + 5 * VALUE_COST + 4 + 10);
}

#[test]
fn rows_that_fit_the_budget_stay_in_one_call() {
    let rows = blob_rows(4, 100);

    let calls = split_by_cost(&rows, 4 * row_cost(&rows[0]));

    assert_eq!(calls.iter().map(|call| call.len()).collect::<Vec<_>>(), [4]);
}

#[test]
fn rows_past_the_budget_are_split_in_order_and_each_call_fits() {
    let rows = blob_rows(10, 100);
    let budget = 3 * row_cost(&rows[0]);

    let calls = split_by_cost(&rows, budget);

    assert_eq!(
        calls.iter().map(|call| call.len()).collect::<Vec<_>>(),
        [3, 3, 3, 1]
    );
    let flat: Vec<_> = calls.iter().flat_map(|call| call.iter()).collect();
    assert_eq!(
        flat,
        rows.iter().collect::<Vec<_>>(),
        "no row lost or reordered"
    );
}

#[test]
fn a_row_larger_than_the_budget_goes_alone() {
    let mut rows = blob_rows(1, 10);
    rows.extend(blob_rows(1, 5_000));
    rows.extend(blob_rows(1, 10));

    let calls = split_by_cost(&rows, 1_000);

    assert_eq!(
        calls.iter().map(|call| call.len()).collect::<Vec<_>>(),
        [1, 1, 1]
    );
}

#[test]
fn no_rows_make_no_calls() {
    assert!(split_by_cost(&[], 1_000).is_empty());
}

#[test]
fn a_batch_past_the_budget_runs_as_several_calls_in_one_transaction() {
    let fakes = crate::testing::fakes();
    let db = items_in(connection());
    // Five rows of 3 MiB: 15 MiB, two or three calls at 8 MiB each.
    let rows = blob_rows(5, 3 * 1024 * 1024);

    let changed = db
        .execute_batch(INSERT_BLOB, &rows)
        .expect("the batch runs");

    assert_eq!(changed, 5);
    assert_eq!(count(&db), 5);
    let calls = fakes.sql_batch_calls();
    assert!(calls.len() > 1, "{calls:?}");
    assert_eq!(calls.iter().sum::<usize>(), 5);
    assert!(
        db.execute("BEGIN", &[]).is_ok(),
        "the SDK's own transaction is over"
    );
}

#[test]
fn a_failing_row_of_a_later_call_is_named_by_its_index_in_the_whole_batch_and_undoes_all() {
    let db = items();
    let mut rows = blob_rows(5, 3 * 1024 * 1024);
    // The fourth row repeats the name of the first.
    rows[3][0] = SqlValue::from("row 0");

    let failure = db
        .execute_batch(INSERT_BLOB, &rows)
        .expect_err("the fourth row repeats a name");

    assert_eq!(failure.row, Some(3));
    assert!(
        matches!(failure.error, SqlError::Constraint(_)),
        "{failure:?}"
    );
    assert_eq!(count(&db), 0, "the calls before it are undone with it");
}

#[test]
fn a_split_batch_joins_a_transaction_the_gadget_already_holds() {
    let db = items();
    db.execute("BEGIN", &[])
        .expect("a transaction of the gadget's own");
    let rows = blob_rows(5, 3 * 1024 * 1024);

    let changed = db
        .execute_batch(INSERT_BLOB, &rows)
        .expect("the batch runs");

    assert_eq!(changed, 5);
    db.execute("ROLLBACK", &[]).expect("the gadget decides");
    assert_eq!(count(&db), 0);
}

#[test]
fn a_split_batch_in_a_transaction_resource_joins_it_and_does_not_end_it() {
    let db = items();
    let transaction = db.begin(BeginMode::Deferred).expect("begins");
    let rows = blob_rows(5, 3 * 1024 * 1024);

    transaction
        .execute_batch(INSERT_BLOB, &rows)
        .expect("the batch runs");

    transaction.rollback().expect("the gadget decides");
    assert_eq!(count(&db), 0);
}

// =========================================================
// Transactions
// =========================================================

#[test]
fn a_committed_transaction_keeps_its_statements() {
    let db = items();

    let transaction = db.begin(BeginMode::Immediate).expect("begins");
    transaction
        .execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("runs");
    let seen = transaction
        .query("SELECT count(*) FROM items", &[])
        .expect("reads");
    transaction.commit().expect("commits");

    assert_eq!(seen, [Row(vec![SqlValue::Integer(1)])]);
    assert_eq!(count(&db), 1);
}

#[test]
fn a_rolled_back_transaction_keeps_nothing() {
    let db = items();

    let transaction = db.begin(BeginMode::Deferred).expect("begins");
    transaction
        .execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("runs");
    transaction.rollback().expect("rolls back");

    assert_eq!(count(&db), 0);
}

#[test]
fn a_transaction_dropped_without_an_end_is_rolled_back() {
    let db = items();

    {
        let transaction = db.begin(BeginMode::Immediate).expect("begins");
        transaction
            .execute(INSERT_NAME, &[SqlValue::from("a")])
            .expect("runs");
    }

    assert_eq!(count(&db), 0);
    db.execute("BEGIN", &[]).expect("nothing is left open");
}

#[test]
fn a_function_that_leaves_with_an_error_rolls_its_transaction_back() {
    fn import(db: &SqlHandle) -> Result<(), SqlError> {
        let transaction = db.begin(BeginMode::Immediate)?;
        transaction.execute(INSERT_NAME, &[SqlValue::from("a")])?;
        transaction.execute(INSERT_NAME, &[SqlValue::from("a")])?;
        transaction.commit()
    }
    let db = items();

    assert!(import(&db).is_err());

    assert_eq!(count(&db), 0);
}

#[test]
fn a_second_transaction_fails_while_one_is_open_and_after_a_begin_of_the_gadget() {
    let db = items();
    let first = db.begin(BeginMode::Immediate).expect("begins");
    assert!(matches!(
        db.begin(BeginMode::Immediate),
        Err(SqlError::InvalidStatement(_))
    ));
    first.rollback().expect("ends");

    db.execute("BEGIN", &[]).expect("the gadget's own");
    assert!(matches!(
        db.begin(BeginMode::Deferred),
        Err(SqlError::InvalidStatement(_))
    ));
}

#[test]
fn transaction_statements_fail_while_a_transaction_is_open() {
    let db = items();
    let transaction = db.begin(BeginMode::Immediate).expect("begins");

    for sql in ["BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT a", "RELEASE a"] {
        assert!(
            matches!(db.execute(sql, &[]), Err(SqlError::InvalidStatement(_))),
            "{sql}"
        );
        assert!(
            matches!(db.query(sql, &[]), Err(SqlError::InvalidStatement(_))),
            "{sql} as a query"
        );
    }

    transaction.commit().expect("ends");
    db.execute("BEGIN", &[]).expect("allowed again");
}

#[test]
fn a_failing_statement_leaves_the_transaction_open_for_the_gadget_to_end() {
    let db = items();
    let transaction = db.begin(BeginMode::Immediate).expect("begins");
    transaction
        .execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("runs");

    transaction
        .execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect_err("repeats a name");
    transaction
        .commit()
        .expect("the first row is still there to keep");

    assert_eq!(count(&db), 1);
}

// =========================================================
// A transaction SQLite rolled back
// =========================================================

/// Fails on the name `a`, which the tests insert first, and makes SQLite
/// roll back the transaction it runs in.
const ROLLING_BACK: &str = "INSERT OR ROLLBACK INTO items (name) VALUES ('a')";

const NOTE: &str = "the statement failed and SQLite rolled the transaction back";

fn refused_until(error: &SqlError, end: &str) -> bool {
    matches!(error, SqlError::InvalidStatement(text)
        if text.contains(&format!("end it with {end} before running another statement")))
}

#[test]
fn after_sqlite_rolled_back_a_begun_transaction_every_statement_fails_until_rollback() {
    let db = items();
    db.execute("BEGIN", &[]).expect("begins");
    db.execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("the first write");

    let failed = db
        .execute(ROLLING_BACK, &[])
        .expect_err("the name is taken");
    let write = db
        .execute(INSERT_NAME, &[SqlValue::from("b")])
        .expect_err("refused");
    let read = db
        .query("SELECT count(*) FROM items", &[])
        .expect_err("refused");
    let batch = db
        .execute_batch(INSERT_NAME, &named(&["c"]))
        .expect_err("refused");
    db.execute("ROLLBACK", &[]).expect("the rollback ends it");
    db.execute(INSERT_NAME, &[SqlValue::from("d")])
        .expect("the next write runs");

    assert!(
        matches!(&failed, SqlError::Constraint(text) if text.contains(NOTE)),
        "{failed:?}"
    );
    assert!(refused_until(&write, "ROLLBACK"), "{write:?}");
    assert!(refused_until(&read, "ROLLBACK"), "{read:?}");
    assert!(refused_until(&batch.error, "ROLLBACK"), "{batch:?}");
    assert_eq!(count(&db), 1);
}

#[test]
fn a_commit_after_sqlite_rolled_back_a_begun_transaction_fails_and_ends_it() {
    let db = items();
    db.execute("BEGIN", &[]).expect("begins");
    db.execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("the first write");
    db.execute(ROLLING_BACK, &[])
        .expect_err("the name is taken");

    let commit = db.execute("COMMIT", &[]).expect_err("nothing to commit");
    db.execute(INSERT_NAME, &[SqlValue::from("b")])
        .expect("the commit ended it");

    assert!(
        matches!(&commit, SqlError::InvalidStatement(text) if text.contains("nothing was committed")),
        "{commit:?}"
    );
    assert_eq!(count(&db), 1);
}

#[test]
fn a_transaction_sqlite_rolled_back_refuses_statements_until_its_rollback() {
    let db = items();
    let transaction = db.begin(BeginMode::Immediate).expect("begins");
    transaction
        .execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("the first write");

    let failed = transaction
        .execute(ROLLING_BACK, &[])
        .expect_err("the name is taken");
    let write = transaction
        .execute(INSERT_NAME, &[SqlValue::from("b")])
        .expect_err("refused");
    let another = db.begin(BeginMode::Deferred).err();
    transaction.rollback().expect("the rollback ends it");
    db.execute(INSERT_NAME, &[SqlValue::from("c")])
        .expect("the next write runs");

    assert!(
        matches!(&failed, SqlError::Constraint(text) if text.contains(NOTE)),
        "{failed:?}"
    );
    assert!(refused_until(&write, "its rollback"), "{write:?}");
    assert!(
        another
            .as_ref()
            .is_some_and(|error| refused_until(error, "its rollback")),
        "{another:?}"
    );
    assert_eq!(count(&db), 1);
}

#[test]
fn the_commit_of_a_transaction_sqlite_rolled_back_fails_and_ends_it() {
    let db = items();
    let transaction = db.begin(BeginMode::Immediate).expect("begins");
    transaction
        .execute(INSERT_NAME, &[SqlValue::from("a")])
        .expect("the first write");
    transaction
        .execute(ROLLING_BACK, &[])
        .expect_err("the name is taken");

    let commit = transaction.commit().expect_err("nothing to commit");
    db.execute(INSERT_NAME, &[SqlValue::from("b")])
        .expect("the commit ended it");

    assert!(
        matches!(&commit, SqlError::InvalidStatement(text) if text.contains("nothing was committed")),
        "{commit:?}"
    );
    assert_eq!(count(&db), 1);
}

/// `?` drops the transaction at the first failure, which ends it, so the
/// next call of the gadget runs.
#[test]
fn a_function_that_leaves_with_sqlite_s_rollback_leaves_nothing_behind() {
    fn import(db: &SqlHandle) -> Result<(), SqlError> {
        let transaction = db.begin(BeginMode::Immediate)?;
        transaction.execute(INSERT_NAME, &[SqlValue::from("a")])?;
        transaction.execute(ROLLING_BACK, &[])?;
        transaction.execute(INSERT_NAME, &[SqlValue::from("b")])?;
        transaction.commit()
    }
    let db = items();

    assert!(import(&db).is_err());

    assert_eq!(count(&db), 0);
    db.execute(INSERT_NAME, &[SqlValue::from("c")])
        .expect("nothing is left to end");
}

#[test]
fn a_connection_that_could_not_open_fails_begin_and_batch_with_its_error() {
    let handle = SqlHandle {
        inner: Err(SqlError::Other("the gadget's database is not open".into())),
    };
    let expected = SqlError::Other("the gadget's database is not open".into());

    assert_eq!(
        handle.begin(BeginMode::Immediate).err(),
        Some(expected.clone())
    );
    let failure = handle
        .execute_batch(INSERT_NAME, &named(&["a"]))
        .expect_err("fails");
    assert_eq!(failure.row, None);
    assert_eq!(failure.error, expected);
}

#[test]
fn a_batch_error_reads_with_its_row_and_its_cause() {
    let with_row = BatchError {
        row: Some(7),
        error: SqlError::Busy("execute: database is locked".into()),
    };
    let without = BatchError {
        row: None,
        error: SqlError::Busy("execute: database is locked".into()),
    };

    assert_eq!(
        with_row.to_string(),
        "run row 7 of the batch: execute: database is locked"
    );
    assert_eq!(without.to_string(), "execute: database is locked");
    assert!(std::error::Error::source(&with_row).is_some());
}

/// The host stops a gadget that hands it more than 48 MiB in one call, so
/// the writer hands a large write over in pieces.
#[test]
fn a_large_write_reaches_the_host_in_pieces() {
    use std::io::Write;

    let fakes = crate::testing::fakes();
    let content: Vec<u8> = (0..10_u8).collect();
    let database = connection();
    let transaction = database.begin(BeginMode::Immediate).expect("begin");
    let mut writer = transaction.create_blob("large").expect("create");
    assert_eq!(writer.call_bytes, 8 * 1024 * 1024);
    writer.call_bytes = 4;
    writer.buffer_bytes = 4;

    writer.write_all(&content).expect("write");
    writer.finish().expect("finish");

    let calls = fakes.sql_blob_appends();
    assert_eq!(calls, [4, 4, 2]);
    let stored = database.open_blob("large").expect("open").expect("stored");
    assert_eq!(stored.size_bytes(), content.len() as u64);
    let tail = stored.read_at(content.len() as u64 - 4, 4).expect("read");
    assert_eq!(tail, content[content.len() - 4..]);
}

// =========================================================
// A transaction as a closure
// =========================================================

/// A connection with an empty table `t`.
fn table() -> SqlHandle {
    let db = connection();
    db.execute("CREATE TABLE t (a INTEGER NOT NULL)", &[])
        .expect("creates");
    db
}

fn rows_in_t(db: &SqlHandle) -> usize {
    db.query("SELECT a FROM t", &[]).expect("queries").len()
}

#[test]
fn a_closure_that_succeeds_commits_and_gives_its_value() {
    crate::testing::fakes();
    let db = table();

    let value = db.transaction(|transaction| -> Result<u8, SqlError> {
        transaction.execute("INSERT INTO t VALUES (1)", &[])?;
        Ok(7)
    });

    assert_eq!(value, Ok(7));
    assert_eq!(rows_in_t(&db), 1);
    db.begin(BeginMode::Immediate)
        .expect("no transaction is left open");
}

#[test]
fn a_closure_that_fails_leaves_nothing_behind() {
    crate::testing::fakes();
    let db = table();

    let result = db.transaction(|transaction| -> Result<(), SqlError> {
        transaction.execute("INSERT INTO t VALUES (1)", &[])?;
        Err(SqlError::Other("stop".into()))
    });

    assert_eq!(result, Err(SqlError::Other("stop".into())));
    assert_eq!(rows_in_t(&db), 0);
    db.begin(BeginMode::Immediate)
        .expect("no transaction is left open");
}

#[test]
fn a_question_mark_in_the_closure_rolls_back_into_a_boxed_error() {
    crate::testing::fakes();
    let db = table();

    let error = db
        .transaction(|transaction| -> Result<(), Box<dyn std::error::Error>> {
            transaction.execute("INSERT INTO t VALUES (1)", &[])?;
            transaction.execute("INSERT INTO t VALUES (NULL)", &[])?;
            Ok(())
        })
        .expect_err("a NOT NULL column");

    assert!(
        error
            .to_string()
            .contains("NOT NULL constraint failed: t.a"),
        "{error}"
    );
    assert_eq!(rows_in_t(&db), 0);
}

#[test]
fn a_failed_commit_is_the_error_and_keeps_nothing() {
    crate::testing::fakes();
    let db = table();
    db.execute("CREATE TABLE parent (id INTEGER PRIMARY KEY)", &[])
        .expect("creates");
    db.execute(
        "CREATE TABLE child (p REFERENCES parent DEFERRABLE INITIALLY DEFERRED)",
        &[],
    )
    .expect("creates");

    // The missing parent is found at the commit, not at the insert.
    let result = db.transaction(|transaction| -> Result<(), SqlError> {
        transaction.execute("INSERT INTO t VALUES (1)", &[])?;
        transaction.execute("INSERT INTO child VALUES (9)", &[])?;
        Ok(())
    });

    assert!(
        matches!(&result, Err(SqlError::Constraint(text)) if text.starts_with("commit: ")),
        "{result:?}"
    );
    assert_eq!(rows_in_t(&db), 0);
    db.begin(BeginMode::Immediate)
        .expect("no transaction is left open");
}

#[test]
fn a_transaction_that_cannot_begin_does_not_run_the_closure() {
    crate::testing::fakes();
    let db = table();
    let open = db.begin(BeginMode::Immediate).expect("begin");
    let mut ran = false;

    let result = open.transaction(|_| -> Result<(), SqlError> {
        ran = true;
        Ok(())
    });

    assert!(
        matches!(result, Err(SqlError::InvalidStatement(_))),
        "{result:?}"
    );
    assert!(!ran);
}

// =========================================================
// A list as one parameter
// =========================================================

/// The first column of each row that `sql` finds with `list` as `?1`.
fn found(db: &SqlHandle, sql: &str, list: SqlValue) -> Vec<SqlValue> {
    db.query(sql, &[list])
        .expect("queries")
        .into_iter()
        .map(|row| row.0[0].clone())
        .collect()
}

#[test]
fn a_list_is_a_json_array_in_one_text() {
    assert_eq!(SqlValue::list([3_i64, -4]), SqlValue::Text("[3,-4]".into()));
    assert_eq!(
        SqlValue::list(["plain", "a \"quote\""]),
        SqlValue::Text(r#"["plain","a \"quote\""]"#.into())
    );
    assert_eq!(
        SqlValue::list(vec!["owned".to_owned()]),
        SqlValue::Text(r#"["owned"]"#.into())
    );
}

#[test]
fn a_borrowed_list_is_passed_as_its_items_are() {
    let ids = vec![3_i64, -4];
    let names = vec!["a".to_owned()];

    assert_eq!(SqlValue::list(&ids), SqlValue::Text("[3,-4]".into()));
    assert_eq!(SqlValue::list(&names), SqlValue::Text(r#"["a"]"#.into()));
}

#[test]
fn a_list_of_integers_is_matched_exactly_up_to_the_ends_of_their_range() {
    crate::testing::fakes();
    let db = connection();
    db.execute("CREATE TABLE t (id INTEGER PRIMARY KEY)", &[])
        .expect("creates");
    // 2^53 + 1 is the first integer that a JSON reader with doubles loses.
    let wanted = [i64::MIN, (1 << 53) + 1, i64::MAX];
    for id in wanted.into_iter().chain([1 << 53, 0]) {
        db.execute("INSERT INTO t VALUES (?1)", &[id.into()])
            .expect("inserts");
    }

    let ids = found(
        &db,
        "SELECT id FROM t WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY id",
        SqlValue::list(wanted),
    );

    assert_eq!(ids, wanted.map(SqlValue::Integer));
}

#[test]
fn a_list_of_texts_matches_quotes_and_a_nul() {
    crate::testing::fakes();
    let db = connection();
    db.execute("CREATE TABLE t (name TEXT PRIMARY KEY)", &[])
        .expect("creates");
    let wanted = ["a \"quote\"", "a\0b"];
    for name in wanted.into_iter().chain(["a", "other"]) {
        db.execute("INSERT INTO t VALUES (?1)", &[name.into()])
            .expect("inserts");
    }

    let names = found(
        &db,
        "SELECT name FROM t WHERE name IN (SELECT value FROM json_each(?1)) ORDER BY name",
        SqlValue::list(wanted),
    );

    assert_eq!(names, ["a\0b", "a \"quote\""].map(SqlValue::from));
}

#[test]
fn an_empty_list_matches_nothing_and_its_not_in_matches_everything() {
    crate::testing::fakes();
    let db = connection();
    db.execute("CREATE TABLE t (id INTEGER PRIMARY KEY)", &[])
        .expect("creates");
    db.execute("INSERT INTO t VALUES (1), (2)", &[])
        .expect("inserts");
    let empty = || SqlValue::list(Vec::<i64>::new());

    let in_list = found(
        &db,
        "SELECT id FROM t WHERE id IN (SELECT value FROM json_each(?1))",
        empty(),
    );
    let not_in_list = found(
        &db,
        "SELECT id FROM t WHERE id NOT IN (SELECT value FROM json_each(?1)) ORDER BY id",
        empty(),
    );

    assert_eq!(in_list, []);
    assert_eq!(not_in_list, [1_i64, 2].map(SqlValue::from));
}

// =========================================================
// What a blob writer collects
// =========================================================

/// A writer of the blob `b` that collects up to `buffer_bytes`.
fn writer_that_collects<'transaction>(
    transaction: &'transaction Transaction<'_>,
    buffer_bytes: usize,
) -> BlobWriter<'transaction> {
    let mut writer = transaction.create_blob("b").expect("create");
    writer.buffer_bytes = buffer_bytes;
    writer
}

/// The content of the blob `b`, or `None` without one.
fn stored(db: &SqlHandle) -> Option<Vec<u8>> {
    let blob = db.open_blob("b").expect("open")?;
    Some(blob.read_at(0, 1024).expect("read"))
}

#[test]
fn a_blob_writer_collects_a_mebibyte_before_it_calls_the_host() {
    crate::testing::fakes();
    let db = connection();
    let transaction = db.begin(BeginMode::Immediate).expect("begin");

    let writer = transaction.create_blob("b").expect("create");

    assert_eq!(writer.buffer_bytes, 1024 * 1024);
}

#[test]
fn small_writes_reach_the_host_together() {
    use std::io::Write;

    let fakes = crate::testing::fakes();
    let db = connection();
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    let mut writer = writer_that_collects(&transaction, 4);

    for piece in [b"ab", b"cd", b"ef"] {
        writer.write_all(piece).expect("write");
    }
    writer.finish().expect("finish");

    assert_eq!(fakes.sql_blob_appends(), [4, 2]);
    assert_eq!(stored(&db).as_deref(), Some(&b"abcdef"[..]));
}

#[test]
fn a_write_as_large_as_the_buffer_follows_what_was_collected() {
    use std::io::Write;

    let fakes = crate::testing::fakes();
    let db = connection();
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    let mut writer = writer_that_collects(&transaction, 4);
    writer.call_bytes = 6;

    writer.write_all(b"ab").expect("write");
    writer.write_all(b"cdefghijkl").expect("write");
    writer.finish().expect("finish");

    assert_eq!(fakes.sql_blob_appends(), [2, 6, 4]);
    assert_eq!(stored(&db).as_deref(), Some(&b"abcdefghijkl"[..]));
}

#[test]
fn a_flush_hands_over_what_the_writer_holds() {
    use std::io::Write;

    let fakes = crate::testing::fakes();
    let db = connection();
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    let mut writer = writer_that_collects(&transaction, 8);

    writer.write_all(b"abc").expect("write");
    assert_eq!(fakes.sql_blob_appends(), Vec::<usize>::new());
    writer.flush().expect("flush");
    writer.flush().expect("nothing is left to flush");

    assert_eq!(fakes.sql_blob_appends(), [3]);
}

#[test]
fn a_writer_that_is_dropped_leaves_no_blob() {
    use std::io::Write;

    crate::testing::fakes();
    let db = connection();
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    let mut writer = writer_that_collects(&transaction, 8);

    writer.write_all(b"abc").expect("write");
    drop(writer);

    assert_eq!(stored(&db), None);
}

/// The [`SqlError`] inside the error of a write.
fn cause(error: std::io::Error) -> SqlError {
    let inner = error.into_inner().expect("it holds a cause");
    *inner.downcast().expect("an SqlError")
}

#[test]
fn the_first_failure_of_a_writer_answers_every_later_call() {
    use std::io::Write;

    let fakes = crate::testing::fakes();
    let db = connection();
    let full = || SqlError::Full("injected".into());
    // The call that meets the failure: a write that has to make room, a
    // write that goes straight to the host, a flush.
    let meets: [fn(&mut BlobWriter<'_>) -> std::io::Result<()>; 3] = [
        |writer| writer.write_all(b"de"),
        |writer| writer.write_all(b"defgh"),
        |writer| writer.flush(),
    ];

    for meet in meets {
        let transaction = db.begin(BeginMode::Immediate).expect("begin");
        let mut writer = writer_that_collects(&transaction, 4);
        writer.write_all(b"abc").expect("write");
        fakes.fail_next_sql(full());

        assert_eq!(meet(&mut writer).map_err(cause), Err(full()));
        assert_eq!(writer.write(b"x").map_err(cause), Err(full()));
        assert_eq!(writer.flush().map_err(cause), Err(full()));
        assert_eq!(writer.finish(), Err(full()));
        assert_eq!(stored(&db), None);
    }
}

#[test]
fn a_finish_that_cannot_hand_over_the_rest_keeps_no_blob() {
    use std::io::Write;

    let fakes = crate::testing::fakes();
    let db = connection();
    let full = || SqlError::Full("injected".into());
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    let mut writer = writer_that_collects(&transaction, 4);
    writer.write_all(b"abc").expect("write");
    fakes.fail_next_sql(full());

    assert_eq!(writer.finish(), Err(full()));
    assert_eq!(stored(&db), None);
}
