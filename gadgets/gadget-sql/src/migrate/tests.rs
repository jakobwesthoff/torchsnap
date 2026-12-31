// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;
use rusqlite::limits::Limit;

use super::{Migrated, run as run_stoppable};
use crate::limits::{
    MAX_MIGRATION_INSTRUCTIONS, MAX_MIGRATION_SQL_BYTES, MIGRATION_TOO_LARGE, MigrationTooLarge,
};

/// [`run_stoppable`] with nothing that stops it, as the SDK's fake runs.
fn run(conn: &mut Connection, migrations: &[(&str, &str)]) -> anyhow::Result<Option<Migrated>> {
    run_stoppable(conn, migrations, &|| false)
}

/// A connection with the confinement and the rules of a gadget's, as the
/// host and the SDK's fake open one.
fn gadget_connection() -> Connection {
    let mut conn = Connection::open_in_memory().expect("an in-memory database opens");
    conn.pragma_update(None, "foreign_keys", true)
        .expect("foreign_keys is a plain pragma");
    crate::confine::confine_connection(&mut conn).expect("the confinement installs");
    crate::restrict(&mut conn).expect("the gadget's rules install");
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
    let mut conn = gadget_connection();

    run(
        &mut conn,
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
fn a_run_says_from_which_count_to_which_it_migrated() {
    let mut conn = gadget_connection();
    let first = ("a.sql", "CREATE TABLE a (x);");
    let second = ("b.sql", "CREATE TABLE b (y);");

    assert_eq!(run(&mut conn, &[]).expect("nothing to run"), None);
    assert_eq!(
        run(&mut conn, &[first]).expect("the first runs"),
        Some(Migrated { from: 0, to: 1 })
    );
    assert_eq!(
        run(&mut conn, &[first, second]).expect("the second runs"),
        Some(Migrated { from: 1, to: 2 })
    );
    assert_eq!(run(&mut conn, &[first, second]).expect("none left"), None);
}

#[test]
fn migrations_that_ran_do_not_run_again() {
    let mut conn = gadget_connection();
    let first = ("a.sql", "CREATE TABLE a (x);");
    run(&mut conn, &[first]).expect("the first runs");

    run(&mut conn, &[first, ("b.sql", "CREATE TABLE b (y);")]).expect("only the second runs");

    assert_eq!(tables(&conn), ["a", "b"]);
    assert_eq!(user_version(&conn), 2);
}

#[test]
fn no_pending_migration_begins_no_transaction() {
    let mut conn = gadget_connection();
    run(&mut conn, &[]).expect("nothing to run");
    conn.execute_batch("BEGIN").expect("the gadget begins one");

    run(&mut conn, &[]).expect("still nothing to run");

    assert!(
        !conn.is_autocommit(),
        "the gadget's transaction is still open"
    );
    assert_eq!(user_version(&conn), 0);
}

#[test]
fn a_failing_migration_names_itself_and_rolls_back_the_ones_before() {
    let mut conn = gadget_connection();

    let error = run(
        &mut conn,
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
    let mut conn = gadget_connection();

    let error = run(
        &mut conn,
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
    let mut conn = gadget_connection();

    run(
        &mut conn,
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
    let mut conn = gadget_connection();

    run(
        &mut conn,
        &[("a.sql", "CREATE TABLE a (x); PRAGMA user_version = 9;")],
    )
    .expect("runs");

    assert_eq!(user_version(&conn), 1);
}

#[test]
fn a_database_ahead_of_the_declared_migrations_is_refused() {
    let mut conn = gadget_connection();
    conn.execute_batch("PRAGMA user_version = 3").expect("set");

    let error = run(&mut conn, &[("a.sql", "CREATE TABLE a (x);")]).expect_err("ahead");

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
    let mut conn = gadget_connection();
    conn.execute_batch("PRAGMA user_version = -1").expect("set");

    let error = run(&mut conn, &[("a.sql", "CREATE TABLE a (x);")]).expect_err("negative");

    assert!(error.to_string().contains("user_version -1"), "{error:#}");
    assert!(tables(&conn).is_empty());
}

/// A deferred foreign key that the migrations leave broken fails their
/// commit, which rolls them back.
#[test]
fn a_commit_that_fails_rolls_the_migrations_back() {
    let mut conn = gadget_connection();

    let error = run(
        &mut conn,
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

// =========================================================
// The size of a migration's statements
// =========================================================

/// The instructions of the largest statement of `sql`, each statement
/// counted with `EXPLAIN` and then run on `conn`, so a later statement sees
/// the tables of the ones before it.
fn largest_statement(conn: &Connection, sql: &str) -> usize {
    use rusqlite::fallible_iterator::FallibleIterator as _;
    let mut batch = rusqlite::Batch::new(conn, sql);
    let mut largest = 0;
    while let Some(mut statement) = batch.next().expect("the migration parses") {
        let text = statement.expanded_sql().expect("a statement has its text");
        let instructions = conn
            .prepare(&format!("EXPLAIN {text}"))
            .expect("the statement explains")
            .query_map([], |_| Ok(()))
            .expect("the statement explains")
            .count();
        largest = largest.max(instructions);
        statement.raw_query().next().expect("the statement runs");
    }
    largest
}

/// The migration files of every gadget of the workspace, by gadget.
fn workspace_migrations() -> Vec<(String, Vec<String>)> {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut gadgets = Vec::new();
    for entry in std::fs::read_dir(&workspace).expect("the workspace lists") {
        let dir = entry.expect("a workspace entry").path().join("migrations");
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<_> = files
            .map(|file| file.expect("a migration file").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
            .collect();
        paths.sort();
        let sql = paths
            .iter()
            .map(|path| std::fs::read_to_string(path).expect("a migration reads"))
            .collect();
        gadgets.push((dir.display().to_string(), sql));
    }
    gadgets
}

/// A table with a `strftime` default and a seed of `rows` rows in one
/// statement, as a gadget's first migration may hold.
fn seed(rows: usize) -> String {
    let values = (0..rows)
        .map(|i| format!("({i})"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "CREATE TABLE log (n INTEGER, at TEXT NOT NULL \
         DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))); \
         INSERT INTO log (n) VALUES {values};"
    )
}

/// Each bundled gadget's migrations, every other gadget's of the workspace
/// and a seed of 2000 rows compile to at most an eighth of the limit, so a
/// gadget's seed has room to grow.
#[test]
fn every_workspace_migration_and_a_seed_of_2000_rows_fit_the_limit_eight_times() {
    let room = usize::try_from(MAX_MIGRATION_INSTRUCTIONS / 8).expect("positive");
    let mut migrations = workspace_migrations();
    assert!(migrations.len() >= 3, "{migrations:?}");
    migrations.push(("the seed of 2000 rows".to_owned(), vec![seed(2000)]));

    for (gadget, files) in migrations {
        let counted = gadget_connection();
        let largest = files
            .iter()
            .map(|sql| largest_statement(&counted, sql))
            .max()
            .unwrap_or(0);
        assert!(largest <= room, "{gadget}: {largest} instructions");

        let names: Vec<String> = (1..=files.len()).map(|n| n.to_string()).collect();
        let named: Vec<(&str, &str)> = names
            .iter()
            .map(String::as_str)
            .zip(files.iter().map(String::as_str))
            .collect();
        run(&mut gadget_connection(), &named).unwrap_or_else(|error| panic!("{gadget}: {error:#}"));
    }
}

#[test]
fn a_migration_statement_past_the_instruction_limit_fails_as_too_large() {
    let mut conn = gadget_connection();

    // Two instructions a row: about 40 000.
    let error = run(&mut conn, &[("seed.sql", &seed(20_000))]).expect_err("too large");

    assert!(
        error.downcast_ref::<MigrationTooLarge>().is_some(),
        "{error:#}"
    );
    assert!(
        format!("{error:#}").starts_with(MIGRATION_TOO_LARGE),
        "{error:#}"
    );
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
}

/// SQLite counts the SQL length of a migration per statement, up to the
/// largest file the host reads; text after a statement up to the next one,
/// comments and whitespace, counts with the next.
#[test]
fn a_migration_statement_longer_than_the_largest_file_the_host_reads_is_refused() {
    let largest = usize::try_from(MAX_MIGRATION_SQL_BYTES).expect("positive");
    let comment = "-- padding\n";
    let at_the_limit = format!(
        "CREATE TABLE fits (x);\n{}",
        comment.repeat((largest - 23) / comment.len())
    );
    assert!(at_the_limit.len() <= largest);
    let mut conn = gadget_connection();
    run(&mut conn, &[("at.sql", &at_the_limit)]).expect("a file at the limit runs");
    assert_eq!(tables(&conn), ["fits"]);

    let past_the_limit = format!("CREATE TABLE early (x);\n{}", " ".repeat(largest));
    let mut conn = gadget_connection();
    let error =
        run(&mut conn, &[("past.sql", &past_the_limit)]).expect_err("the statement is too long");

    assert!(
        format!("{error:#}").contains("string or blob too big"),
        "{error:#}"
    );
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
}

/// The statements of the gadget's calls get their own limits; the
/// migrations' do not stay on the connection.
#[test]
fn the_limits_of_the_migrations_are_lifted_afterwards() {
    let mut conn = gadget_connection();
    let limits = |conn: &Connection| {
        [Limit::SQLITE_LIMIT_VDBE_OP, Limit::SQLITE_LIMIT_SQL_LENGTH]
            .map(|limit| conn.limit(limit).expect("read a limit"))
    };
    let before = limits(&conn);

    run(&mut conn, &[("a.sql", "CREATE TABLE a (x);")]).expect("runs");
    let failed = run(
        &mut conn,
        &[
            ("a.sql", "CREATE TABLE a (x);"),
            ("b.sql", "SELECT no_such_function();"),
        ],
    );

    assert!(failed.is_err());
    assert_eq!(limits(&conn), before);
}

/// `stop` is asked before each statement, and the migrations roll back
/// from where it said so.
#[test]
fn the_migrations_stop_before_the_statement_where_stop_says_so() {
    let mut conn = gadget_connection();
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 2
    };

    let error = run_stoppable(
        &mut conn,
        &[(
            "a.sql",
            "CREATE TABLE first (x); CREATE TABLE second (x); CREATE TABLE third (x);",
        )],
        &stop,
    )
    .expect_err("stopped");

    assert!(
        format!("{error:#}")
            .contains("run migration a.sql: the migration was stopped before its end"),
        "{error:#}"
    );
    assert_eq!(asked.get(), 3);
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
    assert_eq!(user_version(&conn), 0);
    assert_gadget_rules_are_back(&conn);
}

/// Each statement is stepped once, as `execute_batch` steps it: a query in
/// a migration runs and its rows are not read.
#[test]
fn a_query_in_a_migration_runs_once() {
    let mut conn = gadget_connection();

    run(
        &mut conn,
        &[(
            "a.sql",
            "CREATE TABLE a (x); SELECT * FROM a; PRAGMA table_info(a); INSERT INTO a VALUES (1);",
        )],
    )
    .expect("runs");

    let rows: i64 = conn
        .query_row("SELECT count(*) FROM a", [], |row| row.get(0))
        .expect("count");
    assert_eq!(rows, 1);
}

// =========================================================
// A second connection to the same file
// =========================================================

/// Set by the busy handler of the second connection in
/// [`a_connection_runs_no_migration_another_committed_while_it_waited`].
static SECOND_WAITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Notes that the second connection waits for the lock, and keeps it
/// trying.
fn note_the_wait(_count: i32) -> bool {
    SECOND_WAITS.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::yield_now();
    true
}

/// A given-up worker can still migrate while the gadget's database opens
/// again on a new connection. The new one reads `user_version` before the
/// other commits and waits for the write lock; it then finds the migration
/// run and seeds nothing twice.
#[test]
fn a_connection_runs_no_migration_another_committed_while_it_waited() {
    let path = std::env::temp_dir().join(format!(
        "torchsnap-gadget-sql-race-{}.sqlite3",
        std::process::id()
    ));
    let seed = (
        "seed.sql",
        "CREATE TABLE IF NOT EXISTS seeds (x); INSERT INTO seeds VALUES (1);",
    );
    let first = Connection::open(&path).expect("open the file");
    first
        .pragma_update(None, "journal_mode", "wal")
        .expect("readers do not wait for the writer");
    first
        .busy_timeout(std::time::Duration::from_secs(10))
        .expect("set the busy timeout");
    first
        .execute_batch("BEGIN IMMEDIATE")
        .expect("take the write lock");

    let second = std::thread::spawn({
        let path = path.clone();
        move || {
            let mut conn = Connection::open(&path).expect("open the file");
            conn.busy_handler(Some(note_the_wait))
                .expect("install the busy handler");
            crate::confine::confine_connection(&mut conn).expect("the confinement installs");
            crate::restrict(&mut conn).expect("the gadget's rules install");
            run(&mut conn, &[seed]).map_err(|error| format!("{error:#}"))
        }
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !SECOND_WAITS.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(
            std::time::Instant::now() < until,
            "the second connection never waited"
        );
        std::thread::yield_now();
    }
    first
        .execute_batch(&format!("{} PRAGMA user_version = 1; COMMIT;", seed.1))
        .expect("the first connection migrates");
    let migrated = second.join().expect("the second connection does not panic");
    let seeded: i64 = first
        .query_row("SELECT count(*) FROM seeds", [], |row| row.get(0))
        .expect("count the seeds");
    drop(first);
    for file in ["", "-wal", "-shm"] {
        let file = std::path::PathBuf::from(format!("{}{file}", path.display()));
        if file.exists() {
            std::fs::remove_file(&file).expect("remove the test database");
        }
    }

    let migrated = migrated.expect("the second connection's open succeeds");
    assert_eq!(migrated, None, "the second connection ran nothing");
    assert_eq!(seeded, 1, "the seed ran twice");
}

/// SQLite ends a text at a NUL byte, so the rest of the file would never
/// run while the file counted as run.
#[test]
fn a_migration_with_a_nul_byte_is_refused_before_it_runs() {
    let mut conn = gadget_connection();

    let error = run(
        &mut conn,
        &[("a.sql", "CREATE TABLE early (x);\0CREATE TABLE late (y);")],
    )
    .expect_err("refused");

    assert!(
        format!("{error:#}").contains("migration a.sql holds a NUL byte at byte 23"),
        "{error:#}"
    );
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
    assert_eq!(user_version(&conn), 0);
    assert_gadget_rules_are_back(&conn);
}

/// A migration's `ADD CHECK` would reach SQLite's internal functions as a
/// call's would, so a file that names one stops the open before any
/// pending migration runs.
#[test]
fn a_migration_that_names_an_alter_function_is_refused() {
    let mut conn = gadget_connection();

    let error = run(
        &mut conn,
        &[
            ("a.sql", "CREATE TABLE a (x);"),
            (
                "b.sql",
                "ALTER TABLE a ADD CHECK (Sqlite_Drop_Column(0, 'x', 1) IS NOT NULL);",
            ),
        ],
    )
    .expect_err("b.sql names sqlite_drop_column");

    assert_eq!(
        format!("{error:#}"),
        "migration b.sql names SQLite's internal function sqlite_drop_column, \
         which a gadget's SQL may not name"
    );
    assert!(tables(&conn).is_empty(), "{:?}", tables(&conn));
    assert_eq!(user_version(&conn), 0);
}
