// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const ITEMS: &str = "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);";

/// Repeated in loops that never end; the progress handler stops them.
const ENDLESS_COUNT: &str =
    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";

/// One row of a statement without a loop, so SQLite never looks at its
/// progress handler or an interrupt while it runs: `terms` calls of about
/// 10 ms each, `randomblob` keeping SQLite from computing one call for all.
fn loop_free_statement(terms: usize) -> String {
    format!(
        "SELECT {}",
        vec!["length(upper(hex(randomblob(4000000))))"; terms].join(" + ")
    )
}

fn bounds_in(limit: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: crate::wasm::runtime::host::sql::MAX_RESULT_BYTES,
        abort: None,
    }
}

fn open_in(dir: &tempfile::TempDir) -> GuestDatabase {
    GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        GADGET_BUDGET,
    )
    .expect("open the database")
}

fn insert(database: &GuestDatabase, name: &str) {
    database
        .execute(
            "INSERT INTO items (name) VALUES (?)".to_owned(),
            vec![SqlValue::from(name)],
            bounds_in(Duration::from_secs(10)),
        )
        .expect("insert");
}

fn count(database: &GuestDatabase) -> Vec<Vec<SqlValue>> {
    database
        .query(
            "SELECT count(*) FROM items".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect("count")
}

// =========================================================
// Giving a statement up
// =========================================================

#[test]
fn a_loop_free_statement_ends_the_call_at_its_deadline_and_then_ends_itself() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let started = Instant::now();

    let result = database.query(
        loop_free_statement(150),
        vec![],
        bounds_in(Duration::from_millis(200)),
    );

    let elapsed = started.elapsed();
    assert!(
        matches!(result, Err(GuestSqlError::Abandoned { turned_off: false })),
        "{result:?}"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "the call took {elapsed:?}"
    );
    assert!(
        database.wait_exited(Duration::from_secs(60)),
        "the worker did not end after its statement"
    );
}

#[test]
fn an_abandoned_database_refuses_the_next_statement_at_once() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database
        .query(
            loop_free_statement(150),
            vec![],
            bounds_in(Duration::from_millis(100)),
        )
        .expect_err("the statement is given up");

    let next = database.query(
        "SELECT 1".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );

    assert!(matches!(next, Err(GuestSqlError::Unusable)), "{next:?}");
}

#[test]
fn an_abort_ends_the_call_while_a_statement_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let started = Instant::now();

    let result = database.query(
        loop_free_statement(150),
        vec![],
        StatementBounds {
            abort: Some(Arc::new(AtomicBool::new(true))),
            ..bounds_in(Duration::from_secs(10))
        },
    );

    let elapsed = started.elapsed();
    assert!(
        matches!(result, Err(GuestSqlError::Abandoned { turned_off: true })),
        "{result:?}"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "the call took {elapsed:?}"
    );
}

/// A loop past its deadline is stopped by SQLite within the grace, so its
/// own error reaches the gadget and the database stays in use.
#[test]
fn a_statement_sqlite_stops_answers_with_its_error_and_the_database_stays_usable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let result = database.query(
        ENDLESS_COUNT.to_owned(),
        vec![],
        bounds_in(Duration::from_millis(100)),
    );

    match result {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        ),
        other => panic!("unexpected {other:?}"),
    }
    insert(&database, "after");
    assert_eq!(count(&database), [[SqlValue::Integer(1)]]);
}

// =========================================================
// Dropping the database
// =========================================================

/// SQLite deletes a database's write-ahead log when its last connection
/// closes, so a log left behind means the connection was still open.
#[test]
fn dropping_an_idle_database_closes_it_before_the_drop_returns() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    insert(&database, "kept");
    let log = dir.path().join("storage.sqlite3-wal");
    assert!(log.exists(), "the connection writes through its log");

    drop(database);

    assert!(!log.exists(), "the connection was still open");
}

#[test]
fn dropping_an_abandoned_database_does_not_wait_for_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database
        .query(
            loop_free_statement(300),
            vec![],
            bounds_in(Duration::from_millis(100)),
        )
        .expect_err("the statement is given up");
    let started = Instant::now();

    drop(database);

    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(200),
        "the drop took {elapsed:?}"
    );
}

#[test]
fn dropping_a_busy_database_nobody_waited_for_returns_within_its_wait() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database.start_unwaited(loop_free_statement(300));
    let started = Instant::now();

    drop(database);

    let elapsed = started.elapsed();
    assert!(
        elapsed < CLOSE_WAIT + Duration::from_millis(300),
        "the drop took {elapsed:?}"
    );
}

// =========================================================
// A worker that fails
// =========================================================

#[test]
fn a_worker_that_panicked_leaves_the_database_unusable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let panicked = database.run_panicking();
    let next = database.query(
        "SELECT 1".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );

    assert!(
        matches!(panicked, Err(GuestSqlError::Unusable)),
        "{panicked:?}"
    );
    assert!(matches!(next, Err(GuestSqlError::Unusable)), "{next:?}");
}

// =========================================================
// A transaction the gadget left open
// =========================================================

#[test]
fn the_rollback_ends_a_transaction_the_gadget_left_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database
        .execute(
            "BEGIN".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect("begin");
    insert(&database, "left open");

    let rolled_back = database
        .rollback_open_transaction()
        .expect("the rollback runs");

    assert!(rolled_back);
    assert_eq!(count(&database), [[SqlValue::Integer(0)]]);
}

/// Closing the connection rolls a given-up statement's transaction back,
/// so the rollback has nothing to do and nothing to report.
#[test]
fn an_abandoned_database_has_nothing_to_roll_back() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database
        .query(
            loop_free_statement(150),
            vec![],
            bounds_in(Duration::from_millis(100)),
        )
        .expect_err("the statement is given up");

    let rolled_back = database.rollback_open_transaction();

    assert!(matches!(rolled_back, Ok(false)), "{rolled_back:?}");
}

// =========================================================
// Opening
// =========================================================

#[test]
fn a_migration_sqlite_stops_fails_the_open_with_the_time_limit() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let opened = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![format!("CREATE TABLE endless AS {ENDLESS_COUNT};")],
        bounds_in(Duration::from_millis(100)),
        Arc::default(),
        GADGET_BUDGET,
    );

    match opened {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        ),
        Err(other) => panic!("unexpected {other:?}"),
        Ok(_) => panic!("the migration never ends"),
    }
}

#[test]
fn a_loop_free_migration_is_given_up_and_counted_until_it_ends() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let alive = Arc::new(AtomicUsize::new(0));

    let opened = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![format!(
            "CREATE TABLE heavy AS {};",
            loop_free_statement(150)
        )],
        bounds_in(Duration::from_millis(100)),
        Arc::clone(&alive),
        GADGET_BUDGET,
    );

    assert!(
        matches!(opened, Err(GuestSqlError::Abandoned { turned_off: false })),
        "{:?}",
        opened.map(|_| ())
    );
    assert_eq!(alive.load(Ordering::SeqCst), 1);
}

// =========================================================
// Memory
// =========================================================

/// The statement whose allocation the budget refused fails as the
/// budget's; the connection's memory is back afterwards and it goes on.
#[test]
fn a_statement_past_the_memory_budget_fails_as_out_of_memory_and_the_database_goes_on() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        32 * 1024 * 1024,
    )
    .expect("open the database");
    let held_before = database.memory_used();

    let wide = database.query(
        format!("SELECT {}", ["hex(zeroblob(8000000))"; 3].join(", ")),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );

    assert!(
        matches!(wide, Err(GuestSqlError::OutOfMemory { budget }) if budget == 32 * 1024 * 1024),
        "{wide:?}"
    );
    assert!(
        database.memory_used() <= held_before + 64 * 1024,
        "{} bytes still held, {held_before} before",
        database.memory_used()
    );
    insert(&database, "after");
    assert_eq!(count(&database), [[SqlValue::Integer(1)]]);
}

#[test]
fn a_failure_of_another_kind_is_not_reported_as_out_of_memory() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let failed = database.query(
        "SELECT * FROM missing".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );

    assert!(
        matches!(failed, Err(GuestSqlError::Failed(_))),
        "{failed:?}"
    );
}
