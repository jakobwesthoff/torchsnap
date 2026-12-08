// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::{Connection, params_from_iter};

use super::{
    AfterRollback, BatchFailure, RolledBack, TransactionEnd, after_rollback, execute_batch,
    refuse_transaction_control, refuse_unless_batchable, transaction_end,
};
use crate::failure::{SqlFailure, classify};

fn conn() -> Connection {
    let conn = Connection::open_in_memory().expect("an in-memory database opens");
    conn.execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);")
        .expect("the table is created");
    conn
}

fn names(conn: &Connection) -> Vec<String> {
    let mut statement = conn
        .prepare("SELECT name FROM items ORDER BY id")
        .expect("the query prepares");
    statement
        .query_map([], |row| row.get(0))
        .expect("the query runs")
        .collect::<rusqlite::Result<_>>()
        .expect("the rows read")
}

fn rows(names: &[&str]) -> Vec<Vec<String>> {
    names.iter().map(|name| vec![(*name).to_owned()]).collect()
}

fn run(conn: &Connection, sql: &str, rows: &[Vec<String>]) -> Result<u64, BatchFailure> {
    execute_batch(
        conn,
        sql,
        rows.iter().map(|row| params_from_iter(row.iter())),
        || Ok(()),
    )
}

fn invalid(error: &(dyn std::error::Error + 'static)) -> bool {
    matches!(classify(error), SqlFailure::InvalidStatement(_))
}

// =========================================================
// Which statements a batch runs
// =========================================================

#[test]
fn an_insert_update_delete_or_replace_is_a_batch_statement() {
    for sql in [
        "INSERT INTO items (name) VALUES (?)",
        "insert into items (name) values (?)",
        "UPDATE items SET name = ? WHERE id = 1",
        "DELETE FROM items WHERE name = ?",
        "REPLACE INTO items (name) VALUES (?)",
        "  \n\t INSERT INTO items (name) VALUES (?);",
        "-- a note\nINSERT INTO items (name) VALUES (?)",
        "/* a note */ INSERT INTO items (name) VALUES (?)",
        "/* one */ -- two\n /* three */ DELETE FROM items",
    ] {
        refuse_unless_batchable(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
}

#[test]
fn any_other_statement_is_refused_as_invalid() {
    for sql in [
        "SELECT 1",
        "WITH t AS (SELECT 1) INSERT INTO items (name) SELECT 'a' FROM t",
        "CREATE TABLE other (x)",
        "DROP TABLE items",
        "PRAGMA user_version = 3",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT a",
        "RELEASE a",
        "EXPLAIN INSERT INTO items (name) VALUES (?)",
        "VACUUM",
        "",
        "  -- nothing here\n",
        ";",
        "/* unterminated INSERT INTO items",
        "INSERTS INTO items",
        "\u{e4}INSERT INTO items",
    ] {
        let refused = refuse_unless_batchable(sql).expect_err(sql);
        assert!(invalid(&refused), "{sql}: {refused:?}");
    }
}

#[test]
fn the_refusal_names_the_statement_it_saw() {
    let refused = refuse_unless_batchable("select 1").expect_err("a select is refused");

    let text = refused.to_string();
    assert!(text.contains("SELECT"), "{text}");
    assert!(text.contains("INSERT, UPDATE, DELETE or REPLACE"), "{text}");
}

// =========================================================
// Which statements an open transaction refuses
// =========================================================

#[test]
fn transaction_control_is_refused_while_a_transaction_is_open() {
    for sql in [
        "BEGIN",
        "begin immediate",
        "BEGIN TRANSACTION",
        "COMMIT",
        "END",
        "ROLLBACK",
        "ROLLBACK TO a",
        "SAVEPOINT a",
        "RELEASE a",
        "  /* x */ -- y\n commit;",
    ] {
        let refused = refuse_transaction_control(sql).expect_err(sql);
        assert!(invalid(&refused), "{sql}: {refused:?}");
    }
}

#[test]
fn other_statements_pass_while_a_transaction_is_open() {
    for sql in [
        "SELECT 1",
        "INSERT INTO items (name) VALUES (?)",
        "UPDATE items SET name = 'a'",
        "CREATE TABLE other (x)",
        "WITH t AS (SELECT 1) SELECT * FROM t",
        "PRAGMA user_version",
        "SELECT 'BEGIN'",
        "",
    ] {
        refuse_transaction_control(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
}

// =========================================================
// How a statement ends a transaction
// =========================================================

#[test]
fn commit_and_end_end_a_transaction_as_a_commit() {
    for sql in ["COMMIT", "commit transaction", "END", " -- done\n end;"] {
        assert_eq!(transaction_end(sql), Some(TransactionEnd::Commit), "{sql}");
    }
}

#[test]
fn a_plain_rollback_ends_a_transaction_as_a_rollback() {
    for sql in [
        "ROLLBACK",
        "rollback;",
        "ROLLBACK TRANSACTION",
        "  /* give up */ Rollback Transaction ; -- now\n",
    ] {
        assert_eq!(
            transaction_end(sql),
            Some(TransactionEnd::Rollback),
            "{sql}"
        );
    }
}

/// These end a savepoint, which may leave the transaction open, or hold a
/// statement past the `ROLLBACK`.
#[test]
fn savepoint_ends_and_a_rollback_with_more_after_it_are_no_plain_rollback() {
    for sql in [
        "ROLLBACK TO a",
        "ROLLBACK TRANSACTION TO SAVEPOINT a",
        "RELEASE a",
        "release savepoint a",
        "ROLLBACK; DELETE FROM items",
    ] {
        assert_eq!(
            transaction_end(sql),
            Some(TransactionEnd::Savepoint),
            "{sql}"
        );
    }
}

#[test]
fn other_statements_end_no_transaction() {
    for sql in [
        "BEGIN",
        "SAVEPOINT a",
        "INSERT INTO items (name) VALUES ('ROLLBACK')",
        "SELECT 'COMMIT'",
        "ROLLBACKS",
        "",
    ] {
        assert_eq!(transaction_end(sql), None, "{sql}");
    }
}

// =========================================================
// A transaction SQLite rolled back
// =========================================================

fn text(error: &rusqlite::Error) -> String {
    error.to_string()
}

#[test]
fn a_rollback_ends_a_begun_transaction_sqlite_rolled_back() {
    assert!(matches!(after_rollback("ROLLBACK"), AfterRollback::Ended));
}

#[test]
fn a_commit_ends_a_begun_transaction_sqlite_rolled_back_and_fails() {
    for sql in ["COMMIT", "END TRANSACTION"] {
        match after_rollback(sql) {
            AfterRollback::EndedFailing(error) => {
                assert!(invalid(&error), "{sql}: {error:?}");
                assert!(
                    text(&error).starts_with("nothing was committed: SQLite rolled"),
                    "{sql}: {error}"
                );
            }
            other => panic!("{sql}: {other:?}"),
        }
    }
}

#[test]
fn every_other_statement_is_refused_until_the_gadget_rolls_back() {
    for sql in [
        "INSERT INTO items (name) VALUES ('a')",
        "SELECT 1",
        "BEGIN",
        "ROLLBACK TO a",
        "RELEASE a",
    ] {
        match after_rollback(sql) {
            AfterRollback::Refused(error) => {
                assert!(invalid(&error), "{sql}: {error:?}");
                assert!(
                    text(&error).contains("end it with ROLLBACK"),
                    "{sql}: {error}"
                );
            }
            other => panic!("{sql}: {other:?}"),
        }
    }
}

#[test]
fn a_held_transaction_sqlite_rolled_back_is_ended_through_its_resource() {
    let refusal = RolledBack::Held.refusal();

    assert!(invalid(&refusal), "{refusal:?}");
    assert!(
        text(&refusal).contains("end it with its rollback"),
        "{refusal}"
    );
}

// =========================================================
// Running a batch
// =========================================================

#[test]
fn a_batch_runs_every_row_and_counts_the_changes() {
    let conn = conn();

    let changed = run(
        &conn,
        "INSERT INTO items (name) VALUES (?)",
        &rows(&["a", "b", "c"]),
    )
    .expect("the batch runs");

    assert_eq!(changed, 3);
    assert_eq!(names(&conn), ["a", "b", "c"]);
    assert!(conn.is_autocommit(), "the implicit transaction is over");
}

#[test]
fn a_batch_of_no_rows_changes_nothing_and_still_checks_the_statement() {
    let conn = conn();

    assert_eq!(
        run(&conn, "INSERT INTO items (name) VALUES (?)", &[]).expect("runs"),
        0
    );

    let refused = run(&conn, "SELECT 1", &[]).expect_err("a select is refused");
    assert_eq!(refused.row, None);
    assert!(invalid(refused.error.as_ref()), "{refused:?}");
}

#[test]
fn an_update_batch_counts_the_rows_each_parameter_set_changed() {
    let conn = conn();
    run(
        &conn,
        "INSERT INTO items (name) VALUES (?)",
        &rows(&["a", "b"]),
    )
    .expect("seeded");

    let changed = run(
        &conn,
        "UPDATE items SET name = name || '!' WHERE name = ?",
        &rows(&["a", "b", "missing"]),
    )
    .expect("the batch runs");

    assert_eq!(changed, 2);
    assert_eq!(names(&conn), ["a!", "b!"]);
}

#[test]
fn a_failing_row_rolls_the_whole_batch_back_and_names_its_index() {
    let conn = conn();

    let failure = run(
        &conn,
        "INSERT INTO items (name) VALUES (?)",
        &rows(&["a", "b", "a", "d"]),
    )
    .expect_err("the third row breaks the unique name");

    assert_eq!(failure.row, Some(2));
    assert!(
        matches!(classify(failure.error.as_ref()), SqlFailure::Constraint(_)),
        "{failure:?}"
    );
    assert_eq!(
        names(&conn),
        Vec::<String>::new(),
        "no row of the batch stays"
    );
    assert!(conn.is_autocommit());
}

#[test]
fn a_batch_inside_a_transaction_keeps_the_rows_before_the_failing_one() {
    let conn = conn();
    conn.execute_batch("BEGIN")
        .expect("the caller's transaction begins");
    conn.execute("INSERT INTO items (name) VALUES ('first')", [])
        .expect("a row before the batch");

    let failure = run(
        &conn,
        "INSERT INTO items (name) VALUES (?)",
        &rows(&["a", "b", "a", "d"]),
    )
    .expect_err("the third row breaks the unique name");

    assert_eq!(failure.row, Some(2));
    assert!(
        !conn.is_autocommit(),
        "the caller's transaction is still open"
    );
    assert_eq!(
        names(&conn),
        ["first", "a", "b"],
        "the earlier rows stay for the caller to decide"
    );
    conn.execute_batch("ROLLBACK")
        .expect("the caller rolls back");
    assert_eq!(names(&conn), Vec::<String>::new());
}

#[test]
fn a_batch_inside_a_transaction_does_not_end_it() {
    let conn = conn();
    conn.execute_batch("BEGIN")
        .expect("the caller's transaction begins");

    run(&conn, "INSERT INTO items (name) VALUES (?)", &rows(&["a"])).expect("the batch runs");

    assert!(!conn.is_autocommit());
    conn.execute_batch("ROLLBACK")
        .expect("the caller rolls back");
    assert_eq!(names(&conn), Vec::<String>::new());
}

#[test]
fn the_between_rows_check_stops_the_batch_at_the_row_it_refuses() {
    let conn = conn();
    let mut asked = 0;

    let failure = execute_batch(
        &conn,
        "INSERT INTO items (name) VALUES (?)",
        rows(&["a", "b", "c"])
            .iter()
            .map(|row| params_from_iter(row.iter())),
        || {
            asked += 1;
            if asked == 3 {
                anyhow::bail!("out of time");
            }
            Ok(())
        },
    )
    .expect_err("the third look refuses");

    assert_eq!(failure.row, Some(2));
    assert!(
        format!("{:#}", failure.error).contains("out of time"),
        "{failure:?}"
    );
    assert_eq!(
        names(&conn),
        Vec::<String>::new(),
        "the implicit transaction rolled back"
    );
}

#[test]
fn a_statement_that_does_not_prepare_fails_before_any_row() {
    let conn = conn();

    let failure = run(
        &conn,
        "INSERT INTO nowhere (name) VALUES (?)",
        &rows(&["a"]),
    )
    .expect_err("the table does not exist");

    assert_eq!(failure.row, None);
    assert!(invalid(failure.error.as_ref()), "{failure:?}");
    assert!(conn.is_autocommit());
}

#[test]
fn a_row_with_the_wrong_number_of_parameters_fails_at_its_index() {
    let conn = conn();
    let batch = vec![
        vec!["a".to_owned()],
        vec!["b".to_owned(), "extra".to_owned()],
    ];

    let failure = run(&conn, "INSERT INTO items (name) VALUES (?)", &batch)
        .expect_err("the second row has two parameters");

    assert_eq!(failure.row, Some(1));
    assert!(invalid(failure.error.as_ref()), "{failure:?}");
    assert_eq!(names(&conn), Vec::<String>::new());
}
