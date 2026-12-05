// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;

use super::run;

/// A connection with the confinement and the rules of a gadget's, as the
/// host and the SDK's fake open one.
fn gadget_connection() -> Connection {
    let conn = Connection::open_in_memory().expect("an in-memory database opens");
    conn.pragma_update(None, "foreign_keys", true)
        .expect("foreign_keys is a plain pragma");
    crate::confine::confine_connection(&conn).expect("the confinement installs");
    crate::restrict(&conn).expect("the gadget's rules install");
    conn
}

fn user_version(conn: &Connection) -> i64 {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("read user_version")
}

fn tables(conn: &Connection) -> Vec<String> {
    let mut statement = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .expect("read the schema");
    statement
        .query_map([], |row| row.get(0))
        .expect("read the schema")
        .collect::<rusqlite::Result<_>>()
        .expect("read the schema")
}

/// What the gadget's own statements may do after the migrations: refuse a
/// pragma off the allowlists, and begin and commit transactions.
fn assert_gadget_rules_are_back(conn: &Connection) {
    let refused = conn
        .execute_batch("PRAGMA temp_store = memory")
        .expect_err("the allowlists refuse it");
    assert!(refused.to_string().contains("not authorized"), "{refused}");
    conn.execute_batch("BEGIN; CREATE TABLE after (x); COMMIT;")
        .expect("a gadget's call may control its transactions");
}

#[test]
fn pending_migrations_run_in_one_transaction_and_count_in_user_version() {
    let conn = gadget_connection();

    run(
        &conn,
        &[
            ("a.sql", "CREATE TABLE a (x);"),
            ("b.sql", "CREATE TABLE b (y);"),
        ],
    )
    .expect("both run");

    assert_eq!(tables(&conn), ["a", "b"]);
    assert_eq!(user_version(&conn), 2);
    assert!(conn.is_autocommit(), "the transaction is committed");
    assert_gadget_rules_are_back(&conn);
}

#[test]
fn migrations_that_ran_do_not_run_again() {
    let conn = gadget_connection();
    let first = ("a.sql", "CREATE TABLE a (x);");
    run(&conn, &[first]).expect("the first runs");

    run(&conn, &[first, ("b.sql", "CREATE TABLE b (y);")]).expect("only the second runs");

    assert_eq!(tables(&conn), ["a", "b"]);
    assert_eq!(user_version(&conn), 2);
}

#[test]
fn no_pending_migration_begins_no_transaction() {
    let conn = gadget_connection();
    run(&conn, &[]).expect("nothing to run");
    conn.execute_batch("BEGIN").expect("the gadget begins one");

    run(&conn, &[]).expect("still nothing to run");

    assert!(
        !conn.is_autocommit(),
        "the gadget's transaction is still open"
    );
    assert_eq!(user_version(&conn), 0);
}

#[test]
fn a_failing_migration_names_itself_and_rolls_back_the_ones_before() {
    let conn = gadget_connection();

    let error = run(
        &conn,
        &[
            ("a.sql", "CREATE TABLE a (x);"),
            ("b.sql", "SELECT no_such_function();"),
        ],
    )
    .expect_err("the second fails");

    let error = format!("{error:#}");
    assert!(error.contains("run migration b.sql"), "{error}");
    assert!(error.contains("no such function"), "{error}");
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
    assert_eq!(user_version(&conn), 0);
    assert!(conn.is_autocommit(), "the transaction is rolled back");
    assert_gadget_rules_are_back(&conn);
}

/// A migration that runs `control` after creating a table is refused and
/// keeps nothing.
fn assert_refused(control: &str) {
    let conn = gadget_connection();

    let error = run(
        &conn,
        &[(
            "a.sql",
            &format!("CREATE TABLE early (x); {control}; CREATE TABLE late (y);"),
        )],
    )
    .expect_err("the statement is refused");

    let error = format!("{error:#}");
    assert!(error.contains("not authorized"), "{control}: {error}");
    assert!(tables(&conn).is_empty(), "{control}: {:?}", tables(&conn));
    assert_eq!(user_version(&conn), 0);
    assert_gadget_rules_are_back(&conn);
}

#[test]
fn a_migration_cannot_commit() {
    assert_refused("COMMIT");
}

#[test]
fn a_migration_cannot_end_the_transaction() {
    assert_refused("END TRANSACTION");
}

#[test]
fn a_migration_cannot_roll_back() {
    assert_refused("ROLLBACK");
}

#[test]
fn a_migration_cannot_begin() {
    assert_refused("BEGIN IMMEDIATE");
}

#[test]
fn a_migration_may_use_savepoints() {
    let conn = gadget_connection();

    run(
        &conn,
        &[(
            "a.sql",
            "SAVEPOINT s; CREATE TABLE undone (x); ROLLBACK TO s; RELEASE s; \
             SAVEPOINT t; CREATE TABLE kept (y); RELEASE t;",
        )],
    )
    .expect("savepoints are allowed");

    assert_eq!(tables(&conn), ["kept"]);
    assert_eq!(user_version(&conn), 1);
}

/// The host's `user_version` is the last word, whatever a migration set.
#[test]
fn a_migration_that_sets_user_version_is_counted_by_the_host() {
    let conn = gadget_connection();

    run(
        &conn,
        &[("a.sql", "CREATE TABLE a (x); PRAGMA user_version = 9;")],
    )
    .expect("runs");

    assert_eq!(user_version(&conn), 1);
}

#[test]
fn a_database_ahead_of_the_declared_migrations_is_refused() {
    let conn = gadget_connection();
    conn.execute_batch("PRAGMA user_version = 3").expect("set");

    let error = run(&conn, &[("a.sql", "CREATE TABLE a (x);")]).expect_err("ahead");

    assert!(
        error
            .to_string()
            .contains("has run 3 migrations, more than the 1"),
        "{error:#}"
    );
    assert!(tables(&conn).is_empty());
}

#[test]
fn a_negative_user_version_is_refused() {
    let conn = gadget_connection();
    conn.execute_batch("PRAGMA user_version = -1").expect("set");

    let error = run(&conn, &[("a.sql", "CREATE TABLE a (x);")]).expect_err("negative");

    assert!(error.to_string().contains("user_version -1"), "{error:#}");
    assert!(tables(&conn).is_empty());
}

/// A deferred foreign key that the migrations leave broken fails their
/// commit, which rolls them back.
#[test]
fn a_commit_that_fails_rolls_the_migrations_back() {
    let conn = gadget_connection();

    let error = run(
        &conn,
        &[(
            "a.sql",
            "PRAGMA defer_foreign_keys = ON; \
             CREATE TABLE parent (id INTEGER PRIMARY KEY); \
             CREATE TABLE child (parent_id INTEGER REFERENCES parent (id)); \
             INSERT INTO child VALUES (99);",
        )],
    )
    .expect_err("the commit fails");

    let error = format!("{error:#}");
    assert!(error.contains("commit the migrations"), "{error}");
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
    assert_eq!(user_version(&conn), 0);
    assert!(conn.is_autocommit());
    assert_gadget_rules_are_back(&conn);
}
