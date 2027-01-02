// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::AtomicUsize;

use super::*;
use crate::guest_sql::SleepStep;
use crate::guest_sql::bounds::{BoundsGuard, GuestStatement, LockWait};

/// What the schema of a database without migrations lists: the host's blob
/// tables with their indexes and their trigger.
const BLOB_OBJECTS: [&str; 5] = [
    "sqlite_autoindex_torchsnap_blob_1",
    "sqlite_autoindex_torchsnap_blob_chunk_1",
    "torchsnap_blob",
    "torchsnap_blob_chunk",
    "torchsnap_blob_deleted",
];

const ITEMS: &str = "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);";

/// The terms of a [`loop_free_statement`] whose deadline has passed when it
/// starts: the call is given up after the grace of 250 ms, and 60 terms run
/// about 600 ms on the faster of the two machines named there. The 350 ms
/// between them are for a caller that a loaded machine wakes late.
const GIVEN_UP_TERMS: usize = 60;

/// Repeated in loops that never end; the progress handler stops them.
const ENDLESS_COUNT: &str =
    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";

/// One row of a statement without a loop, so SQLite never looks at its
/// progress handler or an interrupt while it runs: `terms` calls of about
/// 10 ms each on an M4 Pro and about 20 ms on a four-core x86 machine,
/// `randomblob` keeping SQLite from computing one call for all.
fn loop_free_statement(terms: usize) -> String {
    format!(
        "SELECT {}",
        vec!["length(upper(hex(randomblob(4000000))))"; terms].join(" + ")
    )
}

/// Waits until `done` holds, looking again at once, for at most `limit`.
fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + limit;
    while !done() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::yield_now();
    }
    true
}

fn bounds_in(limit: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    }
}

fn open_in(dir: &tempfile::TempDir) -> GuestDatabase {
    open_with_seams(dir, WorkerSeams::default())
}

fn open_with_seams(dir: &tempfile::TempDir, seams: WorkerSeams) -> GuestDatabase {
    GuestDatabase::open_with(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
        seams,
    )
    .expect("open the database")
}

/// Tells the test each time a statement pauses for a lock, and then waits
/// the step as the host does.
struct SignalingWait(Mutex<mpsc::Sender<()>>);

impl LockWait for SignalingWait {
    fn pause(&self) {
        torchsnap_base::best_effort::discard(
            self.0.lock().expect("not poisoned").send(()),
            "a test that stopped listening is already over",
        );
        SleepStep.pause();
    }
}

/// Holds the worker in its first wait for a lock until the test drops the
/// sender, as a step of an open that SQLite cannot interrupt would.
struct HeldWait(Mutex<mpsc::Receiver<()>>);

impl LockWait for HeldWait {
    fn pause(&self) {
        torchsnap_base::best_effort::discard(
            self.0.lock().expect("not poisoned").recv(),
            "the dropped sender is the release",
        );
    }
}

/// A look at the schema that runs the real one, which clears the schema
/// change it noted, and then fails.
fn failing_look(
    conn: &Connection,
) -> rusqlite::Result<Option<torchsnap_gadget_sql::internal_index::InternalIndex>> {
    torchsnap_base::best_effort::discard(
        torchsnap_gadget_sql::internal_index::refuse_schema_after(conn),
        "the real look only clears the note of the change; this one fails either way",
    );
    Err(rusqlite::Error::InvalidQuery)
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
        loop_free_statement(GIVEN_UP_TERMS),
        vec![],
        bounds_in(Duration::ZERO),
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

/// A statement that arrives after its deadline and the grace has nothing
/// left to wait for. Without this rule the outcome raced the worker: it was
/// given up when the worker had not answered yet, and answered with SQLite's
/// interrupt error when it had.
#[test]
fn a_statement_past_its_give_up_time_is_given_up_without_running() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let spent = StatementBounds {
        deadline: Instant::now() - Duration::from_secs(1),
        ..bounds_in(Duration::ZERO)
    };

    for _ in 0..20 {
        let result = database.execute(
            "INSERT INTO items (name) VALUES ('late')".to_owned(),
            vec![],
            spent.clone(),
        );
        assert!(
            matches!(result, Err(GuestSqlError::Abandoned { turned_off: false })),
            "{result:?}"
        );
    }

    assert_eq!(count(&database), vec![vec![SqlValue::Integer(0)]]);
}

#[test]
fn an_abandoned_database_refuses_the_next_statement_at_once() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (_release, held) = mpsc::channel();
    database
        .run_held(bounds_in(Duration::from_millis(100)), held)
        .expect_err("the held job is given up");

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

    let (_release, held) = mpsc::channel();
    let result = database.run_held(
        StatementBounds {
            abort: Some(Arc::new(AtomicBool::new(true))),
            ..bounds_in(Duration::from_secs(10))
        },
        held,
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
    let (_release, held) = mpsc::channel();
    database
        .run_held(bounds_in(Duration::from_millis(100)), held)
        .expect_err("the held job is given up");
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
    let (_release, held) = mpsc::channel();
    database.start_unwaited_held(held);
    let started = Instant::now();

    drop(database);

    let elapsed = started.elapsed();
    assert!(
        elapsed < CLOSE_TIMEOUT + Duration::from_millis(300),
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
    let (_release, held) = mpsc::channel();
    database
        .run_held(bounds_in(Duration::from_millis(100)), held)
        .expect_err("the held job is given up");

    let rolled_back = database.rollback_open_transaction();

    assert!(matches!(rolled_back, Ok(false)), "{rolled_back:?}");
}

// =========================================================
// Given-up workers
// =========================================================

/// Workers whose changes arrive on the returned channel.
fn listened() -> (Arc<GivenUpWorkers>, mpsc::Receiver<GivenUpChange>) {
    let (sender, changes) = mpsc::channel();
    let given_up = Arc::new(GivenUpWorkers::listening(move |change| {
        torchsnap_base::best_effort::discard(sender.send(change), "the test has ended");
    }));
    (given_up, changes)
}

/// A gadget has one note however many of its workers run: the first start
/// and the last end are heard, nothing in between.
#[test]
fn given_up_workers_report_the_first_start_and_the_last_end() {
    let (given_up, changes) = listened();
    let given_up_at = Instant::now();

    given_up.started();
    given_up.started();
    given_up.ended(given_up_at);
    assert_eq!(changes.try_recv(), Ok(GivenUpChange::Running));
    assert!(changes.try_recv().is_err(), "the second worker still runs");
    given_up.ended(given_up_at);

    assert!(matches!(
        changes.try_recv(),
        Ok(GivenUpChange::Ended { .. })
    ));
    assert_eq!(given_up.running(), 0);
}

#[test]
fn given_up_workers_without_a_listener_only_count() {
    let given_up = GivenUpWorkers::default();

    given_up.started();
    assert_eq!(given_up.running(), 1);
    given_up.ended(Instant::now());

    assert_eq!(given_up.running(), 0);
}

#[test]
fn a_given_up_statement_reports_that_it_runs_and_when_it_ended() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (given_up, changes) = listened();
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::clone(&given_up),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");

    let (release, held) = mpsc::channel();
    database
        .run_held(bounds_in(Duration::from_millis(100)), held)
        .expect_err("the held job is given up");

    assert_eq!(changes.try_recv(), Ok(GivenUpChange::Running));
    drop(release);
    assert!(database.wait_exited(Duration::from_secs(10)));
    match changes.try_recv() {
        Ok(GivenUpChange::Ended { ran_for }) => {
            assert!(ran_for > Duration::ZERO, "{ran_for:?}")
        }
        other => panic!("{other:?}"),
    }
}

/// A loop past its deadline is stopped by SQLite within the grace: it is
/// not given up, and nobody hears of it.
#[test]
fn a_statement_stopped_within_its_grace_reports_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (given_up, changes) = listened();
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::clone(&given_up),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");

    let stopped = database.query(
        ENDLESS_COUNT.to_owned(),
        vec![],
        bounds_in(Duration::from_millis(100)),
    );

    assert!(
        matches!(stopped, Err(GuestSqlError::Failed(_))),
        "{stopped:?}"
    );
    drop(database);
    assert!(changes.try_recv().is_err());
    assert_eq!(given_up.running(), 0);
}

// =========================================================
// A database with a full-text table
// =========================================================

fn open_with_an_index(dir: &tempfile::TempDir) -> GuestDatabase {
    GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![
            ITEMS.to_owned(),
            "CREATE VIRTUAL TABLE notes USING fts5(body); CREATE TABLE trig (trig TEXT);"
                .to_owned(),
        ],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database")
}

// =========================================================
// An index on a full-text table's internal table
// =========================================================

/// A migration that indexes an internal table of a full-text table fails
/// the open, and the file keeps none of it.
#[test]
fn a_migration_that_indexes_an_internal_table_fails_the_open() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let opened = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![
            "CREATE VIRTUAL TABLE notes USING fts5(body); \
             CREATE INDEX burn ON notes_data(length(hex(block)));"
                .to_owned(),
        ],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    );

    let Err(error) = opened else {
        panic!("the migration ran");
    };
    let text = format!("{error}");
    assert!(
        text.contains("the index burn on notes_data is not allowed"),
        "{text}"
    );
    let file = crate::raw_connection(&dir.path().join("storage.sqlite3"));
    let objects: Vec<String> = file
        .prepare("SELECT name FROM sqlite_schema ORDER BY name")
        .expect("read the schema")
        .query_map([], |row| row.get(0))
        .expect("read the schema")
        .collect::<rusqlite::Result<_>>()
        .expect("the names are texts");
    assert_eq!(objects, BLOB_OBJECTS);
}

/// A gadget's statement cannot index one either, and the next statement is
/// not held up by the refusal.
#[test]
fn a_statement_that_indexes_an_internal_table_fails_and_the_database_goes_on() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with_an_index(&dir);

    let refused = database
        .execute(
            "CREATE INDEX burn ON notes_data(length(hex(block)))".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect_err("the index is refused");

    assert!(
        format!("{refused}").contains("indexes on the internal tables of the full-text table"),
        "{refused}"
    );
    assert_eq!(count(&database), [[SqlValue::Integer(0)]]);
}

/// A rename gives a full-text table the names of tables a gadget made
/// before, and whatever sits on them. The statement ends with the refusal
/// and the database is not used again; the next open refuses it as well.
#[test]
fn a_rename_that_makes_an_indexed_table_an_internal_one_ends_the_database() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let migrations = vec![
        ITEMS.to_owned(),
        "CREATE VIRTUAL TABLE bar USING fts3(body); \
         CREATE TABLE foo_stat (id INTEGER PRIMARY KEY, value BLOB); \
         CREATE INDEX burn ON foo_stat(length(hex(value)));"
            .to_owned(),
    ];
    let path = dir.path().join("storage.sqlite3");
    let open = || {
        GuestDatabase::open(
            &path,
            migrations.clone(),
            bounds_in(Duration::from_secs(10)),
            Arc::default(),
            DatabaseLimits::GADGET,
        )
    };
    let database = open().expect("open the database");

    let refused = database
        .execute(
            "ALTER TABLE bar RENAME TO foo".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect_err("the rename is refused after it ran");
    let next = database.query(
        "SELECT 1".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );
    drop(database);
    let reopened = open();

    assert!(
        format!("{refused}").contains("the index burn on foo_stat is not allowed"),
        "{refused}"
    );
    assert!(matches!(next, Err(GuestSqlError::Unusable)), "{next:?}");
    let Err(again) = reopened else {
        panic!("the database opened");
    };
    assert!(
        format!("{again:#}").contains("the index burn on foo_stat is not allowed"),
        "{again:#}"
    );
}

/// A look at the schema that fails leaves what the statement did unknown:
/// the database does not take another statement.
#[test]
fn a_look_at_the_schema_that_fails_ends_the_database() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with_seams(
        &dir,
        WorkerSeams {
            look: failing_look,
            ..WorkerSeams::default()
        },
    );

    let failed = database
        .execute(
            "CREATE TABLE other (a)".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect_err("the look fails");
    let next = database.query(
        "SELECT 1".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );

    assert!(
        format!("{failed:#}").contains("the schema could not be checked"),
        "{failed:#}"
    );
    assert!(matches!(next, Err(GuestSqlError::Unusable)), "{next:?}");
}

/// The same rename sent as a query ends the database as well.
#[test]
fn a_rename_that_makes_an_indexed_table_an_internal_one_ends_the_database_as_a_query_too() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![
            "CREATE VIRTUAL TABLE bar USING fts3(body); \
             CREATE TABLE foo_stat (id INTEGER PRIMARY KEY, value BLOB); \
             CREATE INDEX burn ON foo_stat(length(hex(value)));"
                .to_owned(),
        ],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");

    let refused = database
        .query(
            "ALTER TABLE bar RENAME TO foo".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect_err("the rename is refused after it ran");

    assert!(
        format!("{refused}").contains("the index burn on foo_stat is not allowed"),
        "{refused}"
    );
    let next = database.execute(
        "CREATE TABLE other (a)".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );
    assert!(matches!(next, Err(GuestSqlError::Unusable)), "{next:?}");
}

// =========================================================
// VACUUM
// =========================================================

/// `items` filled with `rows` names of 1 KiB, all of them deleted again
/// but `kept`.
fn items_with_free_pages(database: &GuestDatabase, rows: usize, kept: usize) {
    run(
        database,
        &format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) \
             INSERT INTO items (name) SELECT printf('%.*c', 1024, 'x') FROM n"
        ),
    )
    .expect("fill");
    run(database, &format!("DELETE FROM items WHERE id > {kept}")).expect("delete");
}

fn pragma(database: &GuestDatabase, name: &str) -> i64 {
    match run(database, &format!("PRAGMA {name}"))
        .expect("read the pragma")
        .as_slice()
    {
        [row] => match row.as_slice() {
            [SqlValue::Integer(value)] => *value,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The file shrinks to the vacuumed pages, and the WAL is cut to nothing.
#[test]
fn a_gadgets_vacuum_shrinks_its_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    items_with_free_pages(&database, 200, 10);
    let pages_before = pragma(&database, "page_count");

    database
        .vacuum(bounds_in(Duration::from_secs(10)))
        .expect("the VACUUM runs");

    let pages = pragma(&database, "page_count");
    let page_size = pragma(&database, "page_size");
    assert!(pages < pages_before, "{pages} of {pages_before}");
    assert_eq!(pragma(&database, "freelist_count"), 0);
    let file = std::fs::metadata(dir.path().join("storage.sqlite3")).expect("the file");
    assert_eq!(
        file.len(),
        u64::try_from(pages * page_size).expect("positive")
    );
    let wal = std::fs::metadata(dir.path().join("storage.sqlite3-wal")).expect("the WAL");
    assert_eq!(wal.len(), 0);
    assert_eq!(count(&database), [[SqlValue::Integer(10)]]);
}

/// The progress handler stops the VACUUM while it copies the rows, and
/// the database stays as it was. SQLite looks at the handler every 1000
/// instructions, which the copy of 500 rows reaches and that of 150 does
/// not.
#[test]
fn a_vacuum_past_its_deadline_stops_and_keeps_the_data() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    items_with_free_pages(&database, 600, 500);

    let stopped = database.vacuum(bounds_in(Duration::ZERO));

    match stopped {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        ),
        other => panic!("not stopped by its deadline: {other:?}"),
    }
    assert_eq!(count(&database), [[SqlValue::Integer(500)]]);
    assert!(pragma(&database, "freelist_count") > 0);
}

// =========================================================
// Deleted content
// =========================================================

/// Whether `content` is in the database file of `dir`, whose database is
/// closed. Closing has copied the WAL back and removed it.
fn in_the_closed_file(dir: &tempfile::TempDir, content: &str) -> bool {
    assert!(!dir.path().join("storage.sqlite3-wal").exists());
    let bytes = std::fs::read(dir.path().join("storage.sqlite3")).expect("read the database");
    bytes
        .windows(content.len())
        .any(|window| window == content.as_bytes())
}

#[test]
fn a_gadgets_deleted_row_is_overwritten_in_its_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    insert(&database, "deleted-secret-3e8c");
    insert(&database, "stays");
    drop(database);
    assert!(in_the_closed_file(&dir, "deleted-secret-3e8c"));

    let database = open_in(&dir);
    database
        .execute(
            "DELETE FROM items WHERE name <> 'stays'".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect("delete");
    drop(database);

    assert!(!in_the_closed_file(&dir, "deleted-secret-3e8c"));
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
        DatabaseLimits::GADGET,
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
fn a_held_migration_is_given_up_and_counted_until_it_ends() {
    let dir = tempfile::tempdir().expect("create temp dir");
    drop(open_in(&dir));
    let _lock = hold_the_write_lock(&dir);
    let (given_up, changes) = listened();
    let (release, held) = mpsc::channel();

    let opened = GuestDatabase::open_with(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned(), "CREATE TABLE later (x);".to_owned()],
        bounds_in(Duration::from_millis(200)),
        Arc::clone(&given_up),
        DatabaseLimits::GADGET,
        WorkerSeams {
            wait: Arc::new(HeldWait(Mutex::new(held))),
            ..WorkerSeams::default()
        },
    );

    assert!(
        matches!(opened, Err(GuestSqlError::Abandoned { turned_off: false })),
        "{:?}",
        opened.map(|_| ())
    );
    assert_eq!(given_up.running(), 1);
    assert_eq!(changes.try_recv(), Ok(GivenUpChange::Running));
    drop(release);
    assert!(
        matches!(
            changes.recv_timeout(Duration::from_secs(10)),
            Ok(GivenUpChange::Ended { .. })
        ),
        "the given-up migration did not report its end"
    );
    assert_eq!(given_up.running(), 0);
}

/// Two million short statements: none has a loop for the progress handler,
/// and an interrupt that comes between two of them is forgotten. The
/// migrations stop before the next statement once the open passed its
/// deadline, and what comes after the statements never runs. A fast Mac
/// runs 200 000 of them inside the 100 ms deadline, so the count leaves a
/// wide margin.
#[test]
fn migrations_of_many_short_statements_stop_at_the_deadline() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let given_up = Arc::new(GivenUpWorkers::default());
    let started = Instant::now();

    let opened = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![format!(
            "{}CREATE TABLE after_the_statements (x);",
            "SELECT(1);".repeat(2_000_000)
        )],
        bounds_in(Duration::from_millis(100)),
        Arc::clone(&given_up),
        DatabaseLimits::GADGET,
    );

    assert!(opened.is_err(), "the migrations ran to their end");
    assert!(
        wait_until(Duration::from_secs(5), || given_up.running() == 0),
        "the given-up migrations still run {:?} after the open began",
        started.elapsed()
    );
    assert!(!has_table(&dir, "after_the_statements"));
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 0);
}

// =========================================================
// Migrations
//
// The pending migrations of an open run in one transaction that the host
// begins and commits, so a migration that fails leaves the database as it
// was and runs again, whole, at the next open.
// =========================================================

fn open_migrated(
    dir: &tempfile::TempDir,
    migrations: &[&str],
) -> Result<GuestDatabase, GuestSqlError> {
    GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        migrations.iter().map(|sql| (*sql).to_owned()).collect(),
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
}

/// The error of an open that must fail.
fn open_error(dir: &tempfile::TempDir, migrations: &[&str]) -> String {
    match open_migrated(dir, migrations) {
        Err(GuestSqlError::Failed(error)) => format!("{error:#}"),
        Err(other) => panic!("unexpected {other:?}"),
        Ok(_) => panic!("the migrations ran"),
    }
}

/// A value of the closed database, read as another process would.
fn read_back(dir: &tempfile::TempDir, sql: &str) -> i64 {
    crate::raw_connection(&dir.path().join("storage.sqlite3"))
        .query_row(sql, [], |row| row.get(0))
        .expect("read the database")
}

fn has_table(dir: &tempfile::TempDir, table: &str) -> bool {
    read_back(
        dir,
        &format!("SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = '{table}'"),
    ) > 0
}

#[test]
fn an_open_says_which_migrations_it_ran() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let ran = |migrations: &[&str]| {
        open_migrated(&dir, migrations)
            .expect("the migrations run")
            .migrated()
            .map(|migrated| (migrated.from, migrated.to))
    };

    assert_eq!(ran(&[]), None);
    assert_eq!(ran(&[ITEMS]), Some((0, 1)));
    assert_eq!(ran(&[ITEMS]), None);
}

/// Commits what the open's transaction holds, writes 4 MiB on its own and
/// then fails.
const COMMITS_AND_FAILS: &str = "COMMIT; \
     CREATE TABLE IF NOT EXISTS pad (b); \
     WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 64) \
     INSERT INTO pad SELECT randomblob(65536) FROM c; \
     SELECT no_such_function();";

#[test]
fn a_migration_that_commits_half_way_keeps_nothing_and_the_file_does_not_grow() {
    let dir = tempfile::tempdir().expect("create temp dir");
    drop(open_migrated(&dir, &[ITEMS]).expect("the first migration runs"));
    let pages = read_back(&dir, "PRAGMA page_count");

    let first = open_error(&dir, &[ITEMS, COMMITS_AND_FAILS]);
    let second = open_error(&dir, &[ITEMS, COMMITS_AND_FAILS]);

    assert!(first.contains("not authorized"), "{first}");
    assert!(second.contains("not authorized"), "{second}");
    assert!(!has_table(&dir, "pad"), "the migration kept its writes");
    assert_eq!(read_back(&dir, "PRAGMA page_count"), pages);
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 1);
}

/// A migration that runs `control` after creating a table: the open fails
/// with the refusal and the table is not there.
fn assert_transaction_control_refused(control: &str) {
    let dir = tempfile::tempdir().expect("create temp dir");

    let error = open_error(
        &dir,
        &[&format!(
            "CREATE TABLE early (x); {control}; CREATE TABLE late (y);"
        )],
    );

    assert!(error.contains("not authorized"), "{control}: {error}");
    assert!(!has_table(&dir, "early"), "{control} kept the first table");
    assert!(!has_table(&dir, "late"), "{control} kept the second table");
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 0);
}

#[test]
fn a_migration_cannot_commit() {
    assert_transaction_control_refused("COMMIT");
}

#[test]
fn a_migration_cannot_end_the_transaction() {
    assert_transaction_control_refused("END");
}

#[test]
fn a_migration_cannot_roll_back_the_transaction() {
    assert_transaction_control_refused("ROLLBACK");
}

#[test]
fn a_migration_cannot_begin_a_transaction() {
    assert_transaction_control_refused("BEGIN");
}

/// SQLite ends a text at a NUL byte; the host refuses such a text rather
/// than drop what follows it.
#[test]
fn a_nul_byte_in_a_migration_or_a_statement_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let error = open_error(&dir, &["CREATE TABLE early (x);\0CREATE TABLE late (y);"]);
    let database = open_in(&dir);
    let refused = run(&database, "SELECT 1\0; DROP TABLE items");

    assert!(
        error.contains("migration 1 holds a NUL byte at byte 23"),
        "{error}"
    );
    assert!(!has_table(&dir, "early"));
    match refused {
        Err(GuestSqlError::Failed(error)) => {
            assert!(format!("{error:#}").contains("nul byte found"), "{error:#}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(count(&database), [[SqlValue::Integer(0)]]);
}

#[test]
fn a_migration_may_use_savepoints() {
    let dir = tempfile::tempdir().expect("create temp dir");

    drop(
        open_migrated(
            &dir,
            &[
                "SAVEPOINT s; CREATE TABLE undone (x); ROLLBACK TO s; RELEASE s; \
               SAVEPOINT t; CREATE TABLE kept (y); RELEASE t;",
            ],
        )
        .expect("the migration runs"),
    );

    assert!(!has_table(&dir, "undone"));
    assert!(has_table(&dir, "kept"));
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 1);
}

/// An update of the gadget adds migrations; an open runs only the ones the
/// database has not run, which would fail if run again.
#[test]
fn an_open_runs_only_the_pending_migrations_and_counts_them_in_user_version() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let tags = "CREATE TABLE tags (name TEXT);";
    let notes = "CREATE TABLE notes (body TEXT);";

    drop(open_migrated(&dir, &[ITEMS, tags]).expect("the first two run"));
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 2);
    let updated = open_migrated(&dir, &[ITEMS, tags, notes]).expect("the third runs");

    assert_eq!(
        run(&updated, "SELECT count(*) FROM notes").expect("the new table"),
        [[SqlValue::Integer(0)]]
    );
    drop(updated);
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 3);
}

#[test]
fn a_failing_migration_rolls_back_the_ones_before_it_in_the_same_open() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let error = open_error(&dir, &[ITEMS, "SELECT no_such_function();"]);

    assert!(error.contains("no such function"), "{error}");
    assert!(!has_table(&dir, "items"));
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 0);
}

/// A database that a later version of the gadget migrated further.
#[test]
fn a_database_with_more_migrations_than_the_gadget_declares_does_not_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    drop(open_migrated(&dir, &[ITEMS, "CREATE TABLE tags (name TEXT);"]).expect("both run"));

    let error = open_error(&dir, &[ITEMS]);

    assert!(error.contains("2 migrations"), "{error}");
    assert_eq!(read_back(&dir, "PRAGMA user_version"), 2);
}

#[test]
fn a_database_with_a_negative_user_version_does_not_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    crate::raw_connection(&dir.path().join("storage.sqlite3"))
        .execute_batch("PRAGMA user_version = -1")
        .expect("set the version");

    let error = open_error(&dir, &[ITEMS]);

    assert!(
        error.starts_with("run database migrations: the database's user_version -1 is negative"),
        "{error}"
    );
    assert!(!has_table(&dir, "items"));
}

/// `[storage.sql]` may list no migration file.
#[test]
fn a_gadget_without_migrations_opens_its_database() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let database = open_migrated(&dir, &[]).expect("the database opens");

    assert_eq!(
        run(&database, "SELECT name FROM sqlite_schema ORDER BY name").expect("read the schema"),
        BLOB_OBJECTS.map(|name| [SqlValue::from(name)])
    );
}

/// The open's `BEGIN IMMEDIATE` waits for the write lock under the
/// deadline of the migrations.
#[test]
fn migrations_waiting_for_the_write_lock_end_at_their_deadline() {
    let dir = tempfile::tempdir().expect("create temp dir");
    drop(open_migrated(&dir, &[ITEMS]).expect("the first migration runs"));
    let _lock = hold_the_write_lock(&dir);

    let opened = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![
            ITEMS.to_owned(),
            "CREATE TABLE tags (name TEXT);".to_owned(),
        ],
        bounds_in(Duration::from_millis(100)),
        Arc::default(),
        DatabaseLimits::GADGET,
    );

    match opened {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        ),
        Err(other) => panic!("unexpected {other:?}"),
        Ok(_) => panic!("the migration ran past the lock"),
    }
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
        DatabaseLimits {
            memory_budget: 32 * 1024 * 1024,
            ..DatabaseLimits::GADGET
        },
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

/// A new page cache first asks for room for 20 pages at once and makes do
/// with one page at a time when it does not get it. A materialized common
/// table expression keeps its rows in a table of its own with such a
/// cache, and the statement then fails on the key, which is the error the
/// gadget gets.
#[test]
fn a_statement_that_fails_on_its_own_after_a_refusal_sqlite_made_do_without_keeps_its_error() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec!["CREATE TABLE ids (id INTEGER PRIMARY KEY);".to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");
    run(&database, "INSERT INTO ids (id) VALUES (1)").expect("insert");
    let refused_before = database.memory_refusals();
    let held = database.leave_room(48 * 1024);

    let inserted = run(
        &database,
        "INSERT INTO ids (id) WITH c (x) AS MATERIALIZED (SELECT 1) SELECT x FROM c",
    );

    database.give_back(held);
    assert!(
        database.memory_refusals() > refused_before,
        "the budget refused nothing"
    );
    match inserted {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("UNIQUE constraint failed"),
            "{error:#}"
        ),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        run(&database, "SELECT count(*) FROM ids").expect("the database goes on"),
        [[SqlValue::Integer(1)]]
    );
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

// =========================================================
// Page caches
//
// Built with SQLITE_ENABLE_MEMORY_MANAGEMENT, SQLite keeps the pages of all
// connections in one group, and a cache at its limit takes the oldest page
// of any connection. The page's memory stays charged to the gadget that
// allocated it, so a gadget would be charged for pages another connection
// uses.
// =========================================================

/// About 2.5 MB in `pages`, one page a row. The page cache of a connection
/// holds 2 MB, and only a table that is larger makes one connection take
/// pages of another in a SQLite that shares them. The test writes it into
/// two databases, about 10 MB with their logs.
const MORE_THAN_A_CACHE_OF_ROWS: &str = "INSERT INTO pages (body) \
     WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 625) \
     SELECT randomblob(4000) FROM c";

#[test]
fn a_gadget_is_not_charged_for_pages_a_host_connection_took_over() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let gadget = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec!["CREATE TABLE pages (body BLOB);".to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the gadget's database");
    run(&gadget, MORE_THAN_A_CACHE_OF_ROWS).expect("fill the gadget's table");
    let scan = "SELECT sum(length(body)) FROM pages";
    run(&gadget, scan).expect("fill the gadget's cache");
    let charged_with_a_full_cache = gadget.memory_used();
    let host = crate::SqlStorage::open(
        dir.path().join("host.sqlite3"),
        &["CREATE TABLE pages (body BLOB);"],
    )
    .expect("open a host store");
    // Idle stores, as the app keeps open: each raises how many pages the
    // shared group may hold, so SQLite does not free the pages the host
    // took over.
    let _idle: Vec<crate::SqlStorage> = (0..2)
        .map(|index| {
            crate::SqlStorage::open(
                dir.path().join(format!("idle-{index}.sqlite3")),
                &["CREATE TABLE unused (a);"],
            )
            .expect("open an idle store")
        })
        .collect();
    host.execute(MORE_THAN_A_CACHE_OF_ROWS, &[])
        .expect("fill the host's table");

    for _ in 0..2 {
        host.query_map(scan, &[], |_| Ok(()))
            .expect("the host scans its table");
        run(&gadget, scan).expect("the gadget scans its table");
    }

    let grown = gadget
        .memory_used()
        .saturating_sub(charged_with_a_full_cache);
    assert!(
        grown <= 256 * 1024,
        "the gadget was charged {grown} bytes more for the same full cache"
    );
}

#[test]
fn sqlite_is_built_with_a_page_cache_of_its_own_per_connection() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let conn = crate::raw_connection(&dir.path().join("plain.sqlite3"));

    let shared: i64 = conn
        .query_row(
            "SELECT sqlite_compileoption_used('ENABLE_MEMORY_MANAGEMENT')",
            [],
            |row| row.get(0),
        )
        .expect("read the build options");

    assert_eq!(shared, 0, "SQLite shares one page cache among connections");
}

// =========================================================
// Pragmas
// =========================================================

fn run(database: &GuestDatabase, sql: &str) -> Result<Vec<Vec<SqlValue>>, GuestSqlError> {
    database.query(sql.to_owned(), vec![], bounds_in(Duration::from_secs(10)))
}

// =========================================================
// One statement per call
// =========================================================

/// Set in the child process of
/// [`many_statements_in_one_call_are_refused_without_overflowing_the_stack`].
const MANY_STATEMENTS_CHILD: &str = "TORCHSNAP_SQL_MANY_STATEMENTS_CHILD";

/// 100 000 statements fit a call's 1 MiB of SQL. Each statement past the
/// first once took a frame of the worker's stack, so the test runs them in
/// a process of its own, which a stack overflow aborts.
#[test]
fn many_statements_in_one_call_are_refused_without_overflowing_the_stack() {
    if std::env::var_os(MANY_STATEMENTS_CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "guest_sql::tests::many_statements_in_one_call_are_refused_without_overflowing_the_stack",
                "--test-threads=1",
            ])
            .env(MANY_STATEMENTS_CHILD, "1")
            .output()
            .expect("the child runs");
        assert!(
            output.status.success(),
            "the child failed: {}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let many = "SELECT(1);".repeat(100_000);

    let executed = database.execute(many.clone(), vec![], bounds_in(Duration::from_secs(10)));
    let queried = run(&database, &many);

    for result in [executed.map(|_| ()), queried.map(|_| ())] {
        match result {
            Err(GuestSqlError::Failed(error)) => assert!(
                format!("{error:#}").contains("Multiple statements provided"),
                "{error:#}"
            ),
            other => panic!("{other:?}"),
        }
    }
    insert(&database, "after");
    assert_eq!(count(&database), [[SqlValue::Integer(1)]]);
}

/// Refused statements fail as SQLite reports a denial of the authorizer.
fn assert_refused(database: &GuestDatabase, sql: &str) {
    match run(database, sql) {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("not authorized"),
            "{sql}: {error:#}"
        ),
        other => panic!("{sql}: {other:?}"),
    }
}

#[test]
fn a_gadget_connection_refuses_pragma_temp_store() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA temp_store = MEMORY");
}

#[test]
fn a_gadget_connection_refuses_setting_cache_size() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA cache_size = 1000000");
}

#[test]
fn a_gadget_connection_refuses_mmap_size() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA mmap_size = 1000000000");
}

/// SQLite re-registers its own `like` for it, and when that fails it sets
/// the flags on the built-in `like` that every connection of the process
/// shares.
#[test]
fn a_gadget_connection_refuses_case_sensitive_like() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA case_sensitive_like = 1");
}

#[test]
fn a_gadget_connection_refuses_a_journal_mode_other_than_wal() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA journal_mode = MEMORY");
}

/// R*Tree's own check takes time in proportion to the index, and a
/// deadline stops it as `quick_check`, which runs it too.
#[test]
fn a_gadget_runs_rtreecheck() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_migrated(
        &dir,
        &["CREATE VIRTUAL TABLE boxes USING rtree(id, x0, x1); \
           INSERT INTO boxes VALUES (1, 0, 1);"],
    )
    .expect("the index is created");

    assert_eq!(
        run(&database, "SELECT rtreecheck('boxes')").expect("allowed"),
        [[SqlValue::Text("ok".into())]]
    );
}

#[test]
fn a_gadget_runs_integrity_check_over_a_table_and_the_whole_database() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    insert(&database, "a");
    let ok = [[SqlValue::Text("ok".into())]];

    assert_eq!(run(&database, "PRAGMA integrity_check").expect("whole"), ok);
    assert_eq!(
        run(&database, "PRAGMA integrity_check(1)").expect("one error"),
        ok
    );
    assert_eq!(
        run(&database, "SELECT * FROM pragma_integrity_check('items')").expect("one table"),
        ok
    );
}

#[test]
fn a_gadget_connection_refuses_writable_schema() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA writable_schema = ON");
}

/// Sort helper threads would allocate without the gadget's owner.
#[test]
fn a_gadget_connection_refuses_pragma_threads() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "PRAGMA threads = 4");
}

#[test]
fn a_gadget_connection_sets_and_reads_user_version() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    run(&database, "PRAGMA user_version = 7").expect("set");

    assert_eq!(
        run(&database, "PRAGMA user_version").expect("read"),
        [[SqlValue::Integer(7)]]
    );
}

#[test]
fn a_gadget_connection_accepts_journal_mode_wal() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let mode = run(&open_in(&dir), "PRAGMA journal_mode = WAL").expect("WAL is the host's");

    assert_eq!(mode, [[SqlValue::Text("wal".into())]]);
}

#[test]
fn a_gadget_connection_reads_the_schema_and_the_host_s_settings() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let columns = run(&database, "SELECT name FROM pragma_table_info('items')").expect("read");
    let cache = run(&database, "PRAGMA cache_size").expect("read");

    assert_eq!(
        columns,
        [
            [SqlValue::Text("id".into())],
            [SqlValue::Text("name".into())]
        ]
    );
    assert_eq!(cache, [[SqlValue::Integer(-2000)]]);
}

#[test]
fn a_migration_that_asks_for_wal_and_foreign_keys_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![format!(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; {ITEMS}"
        )],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("the migration runs");

    assert_eq!(count(&database), [[SqlValue::Integer(0)]]);
}

// =========================================================
// Triggers
//
// Each trigger program a statement fires has its own instruction limit,
// and SQLite enters it without looking at the interrupt, so the work of a
// given-up statement grows with the trigger programs it fires.
// =========================================================

/// Tables `chain_0` to `chain_{links}`, where an insert into one inserts
/// into the next.
fn trigger_chain(database: &GuestDatabase, links: usize) {
    for link in 0..=links {
        run(database, &format!("CREATE TABLE chain_{link} (n)")).expect("create a link");
    }
    for link in 0..links {
        run(
            database,
            &format!(
                "CREATE TRIGGER chain_{link}_fires AFTER INSERT ON chain_{link} \
                 BEGIN INSERT INTO chain_{next} VALUES (1); END",
                next = link + 1
            ),
        )
        .expect("create a trigger");
    }
}

/// A table `t` whose trigger inserts the next number `fan_out` times for
/// each row while the number is below `below`, on a connection with
/// recursive triggers on.
fn recursive_trigger(database: &GuestDatabase, below: usize, fan_out: usize) {
    run(database, "PRAGMA recursive_triggers = ON").expect("turn recursive triggers on");
    run(database, "CREATE TABLE t (n)").expect("create the table");
    let inserts =
        "INSERT INTO t VALUES (new.n + 1 + length(hex(randomblob(1000))) * 0); ".repeat(fan_out);
    run(
        database,
        &format!(
            "CREATE TRIGGER t_fires AFTER INSERT ON t WHEN new.n < {below} BEGIN {inserts}END"
        ),
    )
    .expect("create the trigger");
}

#[test]
fn a_gadget_turns_recursive_triggers_on() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    recursive_trigger(&database, 10, 1);

    run(&database, "INSERT INTO t VALUES (0)").expect("the trigger fires itself");

    assert_eq!(
        run(&database, "SELECT count(*), max(n) FROM t").expect("count"),
        [[SqlValue::Integer(11), SqlValue::Integer(10)]]
    );
}

#[test]
fn a_recursive_trigger_stops_at_the_trigger_depth() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    recursive_trigger(&database, 100, 1);

    let inserted = run(&database, "INSERT INTO t VALUES (0)");

    match inserted {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("triggers nested too deep"),
            "{error:#}"
        ),
        other => panic!("the trigger ran: {other:?}"),
    }
    assert_eq!(
        run(&database, "SELECT count(*) FROM t").expect("count"),
        [[SqlValue::Integer(0)]]
    );
}

/// A trigger that fires itself twice per row stays under the depth limit
/// and still enters its program 2^15 times; SQLite looks at the progress
/// handler across those entries, so the deadline stops it.
#[test]
fn a_fanned_out_recursive_trigger_stops_at_the_deadline() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    recursive_trigger(&database, 15, 2);

    let inserted = database.query(
        "INSERT INTO t VALUES (0)".to_owned(),
        vec![],
        bounds_in(Duration::from_millis(20)),
    );

    match inserted {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        ),
        other => panic!("the trigger ran: {other:?}"),
    }
    assert_eq!(
        run(&database, "SELECT count(*) FROM t").expect("count"),
        [[SqlValue::Integer(0)]]
    );
}

#[test]
fn a_gadget_connection_reads_recursive_triggers() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let recursive = run(&open_in(&dir), "PRAGMA recursive_triggers").expect("read");

    assert_eq!(recursive, [[SqlValue::Integer(0)]]);
}

#[test]
fn a_trigger_chain_deeper_than_16_fails() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    trigger_chain(&database, 17);

    let inserted = run(&database, "INSERT INTO chain_0 VALUES (1)");

    match inserted {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("triggers nested too deep"),
            "{error:#}"
        ),
        other => panic!("the chain ran: {other:?}"),
    }
}

#[test]
fn a_trigger_chain_of_16_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    trigger_chain(&database, 16);

    run(&database, "INSERT INTO chain_0 VALUES (1)").expect("the chain runs");

    assert_eq!(
        run(&database, "SELECT count(*) FROM chain_16").expect("count"),
        [[SqlValue::Integer(1)]]
    );
}

/// Links of the chain that `link_entered` saw run.
static LINKS_ENTERED: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn link_entered(
    ctx: *mut rusqlite::ffi::sqlite3_context,
    _argc: std::ffi::c_int,
    _argv: *mut *mut rusqlite::ffi::sqlite3_value,
) {
    LINKS_ENTERED.fetch_add(1, Ordering::SeqCst);
    // SAFETY: the context of the running call.
    unsafe { rusqlite::ffi::sqlite3_result_int(ctx, 0) };
}

/// The bound of a given-up statement rests on this: SQLite looks at the
/// interrupt and, once 1000 instructions have run since its last look, the
/// progress handler each time it enters a trigger program. Each link here
/// runs more than 1000 instructions and no loop, and a handler that stops
/// the statement at its first call ends the chain when it enters the
/// second link, not at its end.
#[test]
fn a_chain_of_loop_free_triggers_stops_when_it_enters_the_next_trigger() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut conn = crate::raw_connection(&dir.path().join("plain.sqlite3"));
    // SAFETY: the open connection, no data, a callback that only counts.
    let registered = unsafe {
        rusqlite::ffi::sqlite3_create_function_v2(
            conn.handle(),
            c"link_entered".as_ptr(),
            0,
            rusqlite::ffi::SQLITE_UTF8,
            std::ptr::null_mut(),
            Some(link_entered),
            None,
            None,
            None,
        )
    };
    assert_eq!(registered, rusqlite::ffi::SQLITE_OK);
    let work = vec!["length(hex(randomblob(10)))"; 250].join(" + ");
    for link in 0..=16 {
        conn.execute_batch(&format!("CREATE TABLE chain_{link} (n);"))
            .expect("create a link");
    }
    for link in 0..16 {
        conn.execute_batch(&format!(
            "CREATE TRIGGER chain_{link}_fires AFTER INSERT ON chain_{link} \
             BEGIN INSERT INTO chain_{next} VALUES (link_entered() + {work}); END;",
            next = link + 1
        ))
        .expect("create a trigger");
    }
    conn.progress_handler(1000, Some(|| true))
        .expect("install the progress handler");

    let inserted = conn.execute("INSERT INTO chain_0 VALUES (1)", []);

    assert_eq!(
        inserted.map_err(|error| error.sqlite_error_code()),
        Err(Some(rusqlite::ErrorCode::OperationInterrupted))
    );
    assert_eq!(LINKS_ENTERED.load(Ordering::SeqCst), 1);
    conn.progress_handler(1000, None::<fn() -> bool>)
        .expect("remove the progress handler");
    conn.execute("INSERT INTO chain_15 VALUES (1)", [])
        .expect("the connection goes on");
}

// =========================================================
// Functions and tables
// =========================================================

/// One call of these takes time that grows with the product of its
/// arguments' sizes, which no deadline cuts; they are allowed all the
/// same.
#[test]
fn a_gadget_statement_runs_json_patch_json_pretty_and_unhex() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let answered = run(
        &database,
        "SELECT json_patch('{\"a\": 1, \"b\": 2}', '{\"b\": null, \"c\": 3}'), \
         json(jsonb_patch('{\"a\": 1}', '{\"a\": 2}')), \
         json_pretty('[1]', '-'), \
         unhex('6869'), unhex('68-69', '-')",
    );

    assert_eq!(
        answered.expect("the functions run"),
        [[
            SqlValue::Text("{\"a\":1,\"c\":3}".into()),
            SqlValue::Text("{\"a\":2}".into()),
            SqlValue::Text("[\n-1\n]".into()),
            SqlValue::Blob(b"hi".to_vec()),
            SqlValue::Blob(b"hi".to_vec()),
        ]]
    );
}

#[test]
fn a_gadget_statement_refuses_a_function_its_lists_do_not_allow() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "SELECT sqlite_compileoption_get(0)");
}

/// Merging the index takes time in proportion to the gadget's own
/// database, as the `INSERT INTO notes(notes) VALUES ('optimize')` command
/// does, which the authorizer cannot tell from an insert.
#[test]
fn a_gadget_statement_runs_fts3_optimize() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    run(&database, "CREATE VIRTUAL TABLE notes USING fts4(body)").expect("create the index");
    run(&database, "INSERT INTO notes (body) VALUES ('first')").expect("insert");
    run(&database, "INSERT INTO notes (body) VALUES ('second')").expect("insert");

    let optimized = run(&database, "SELECT optimize(notes) FROM notes LIMIT 1");

    assert_eq!(
        optimized.expect("optimize runs"),
        [[SqlValue::Text("Index optimized".into())]]
    );
}

#[test]
fn a_gadget_statement_runs_the_fts_optimize_command() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    run(&database, "CREATE VIRTUAL TABLE notes USING fts5(body)").expect("create the index");
    run(&database, "INSERT INTO notes (body) VALUES ('first')").expect("insert");

    run(&database, "INSERT INTO notes (notes) VALUES ('optimize')").expect("the command runs");

    assert_eq!(
        run(
            &database,
            "SELECT count(*) FROM notes WHERE notes MATCH 'first'"
        )
        .expect("query"),
        [[SqlValue::Integer(1)]]
    );
}

#[test]
fn a_gadget_statement_refuses_reading_dbstat() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(&open_in(&dir), "SELECT count(*) FROM dbstat");
}

/// A table of that module would be read under its own name.
#[test]
fn a_gadget_statement_refuses_a_table_of_the_dbstat_module() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_refused(
        &open_in(&dir),
        "CREATE VIRTUAL TABLE pages USING dbstat(main)",
    );
}

/// SQLite asks the authorizer about its own functions while it rewrites
/// the schema for `ALTER TABLE`.
#[test]
fn a_migration_that_renames_and_drops_columns_and_tables_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![
            "CREATE TABLE old (a, b, c);".to_owned(),
            "ALTER TABLE old ADD COLUMN d; \
             ALTER TABLE old RENAME COLUMN a TO e; \
             ALTER TABLE old DROP COLUMN b; \
             ALTER TABLE old RENAME TO new;"
                .to_owned(),
        ],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("the migrations run");

    let columns = run(&database, "SELECT name FROM pragma_table_info('new')").expect("read");
    assert_eq!(
        columns,
        [
            [SqlValue::Text("e".into())],
            [SqlValue::Text("c".into())],
            [SqlValue::Text("d".into())]
        ]
    );
}

/// SQLite checks the existing rows against a column `ALTER TABLE` adds
/// with a CHECK constraint, a generated NOT NULL column, and any column of
/// a STRICT table, in a nested query of `pragma_quick_check`.
fn assert_a_column_is_added(table: &str, column: &str) {
    let dir = tempfile::tempdir().expect("create temp dir");

    let database = open_migrated(
        &dir,
        &[
            &format!("CREATE TABLE kept (n INTEGER) {table}; INSERT INTO kept (n) VALUES (1);"),
            &format!("ALTER TABLE kept ADD COLUMN {column};"),
        ],
    )
    .unwrap_or_else(|error| panic!("{column}: {error}"));

    assert_eq!(
        run(&database, "SELECT n FROM kept").expect("read"),
        [[SqlValue::Integer(1)]]
    );
    assert_eq!(
        run(&database, "SELECT count(*) FROM pragma_table_xinfo('kept')").expect("read"),
        [[SqlValue::Integer(2)]]
    );
}

#[test]
fn a_migration_adds_a_column_with_a_check_constraint() {
    assert_a_column_is_added("", "label TEXT CHECK (length(label) < 10)");
}

#[test]
fn a_migration_adds_a_generated_not_null_column() {
    assert_a_column_is_added("", "twice INTEGER AS (n * 2) NOT NULL");
}

#[test]
fn a_migration_adds_a_column_to_a_strict_table() {
    assert_a_column_is_added("STRICT", "label TEXT");
}

/// The nested check runs and refuses a default that breaks a STRICT
/// table's types.
#[test]
fn a_column_whose_default_breaks_a_strict_table_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_migrated(
        &dir,
        &["CREATE TABLE kept (n INTEGER) STRICT; INSERT INTO kept (n) VALUES (1);"],
    )
    .expect("the table is created");

    let added = run(
        &database,
        "ALTER TABLE kept ADD COLUMN m INTEGER NOT NULL DEFAULT 'abc'",
    );

    match added {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("type mismatch on DEFAULT"),
            "{error:#}"
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_gadget_runs_quick_check_over_a_table_and_the_whole_database() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    insert(&database, "a");
    let ok = [[SqlValue::Text("ok".into())]];

    assert_eq!(run(&database, "PRAGMA quick_check").expect("whole"), ok);
    assert_eq!(
        run(&database, "PRAGMA quick_check(1)").expect("one error"),
        ok
    );
    assert_eq!(
        run(&database, "SELECT * FROM pragma_quick_check('items')").expect("one table"),
        ok
    );
}

#[test]
fn a_migration_with_a_strftime_default_and_many_rows_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let rows = (0..2000)
        .map(|i| format!("({i})"))
        .collect::<Vec<_>>()
        .join(", ");

    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![format!(
            "CREATE TABLE log (n INTEGER, at TEXT NOT NULL \
             DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))); \
             INSERT INTO log (n) VALUES {rows};"
        )],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("the migration runs");

    assert_eq!(
        run(&database, "SELECT count(*) FROM log WHERE at LIKE '2%'").expect("count"),
        [[SqlValue::Integer(2000)]]
    );
}

/// A seed of 20 000 rows in one statement compiles to about 40 000
/// instructions, two per row.
#[test]
fn a_migration_statement_past_the_migration_instruction_limit_says_it_is_too_large() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let rows = (0..20_000)
        .map(|i| format!("({i})"))
        .collect::<Vec<_>>()
        .join(", ");

    let error = open_error(
        &dir,
        &[&format!(
            "CREATE TABLE log (n INTEGER); INSERT INTO log (n) VALUES {rows};"
        )],
    );

    assert!(
        error.contains(
            "the migration statement compiles to more than 32 768 instructions \
             or needs more memory than SQLite could get"
        ),
        "{error}"
    );
    assert!(!error.contains(TOO_LARGE), "{error}");
    assert!(!has_table(&dir, "log"));
}

#[test]
fn a_gadget_statement_uses_json_and_window_functions() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    insert(&database, "a");
    insert(&database, "b");

    let rows = run(
        &database,
        "SELECT json_object('name', name, 'rank', row_number() OVER (ORDER BY name)) \
         FROM items ORDER BY name",
    )
    .expect("query");

    assert_eq!(
        rows,
        [
            [SqlValue::Text(r#"{"name":"a","rank":1}"#.into())],
            [SqlValue::Text(r#"{"name":"b","rank":2}"#.into())]
        ]
    );
}
/// SQLite's internal functions do not show in its function list, so the
/// ones the guest lists name are added by hand. This is the host's SQLite;
/// the tests of `torchsnap-gadget-sql` check the one of the gadgets
/// workspace.
#[test]
fn every_sqlite_function_is_allowed_or_denied_for_gadgets() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let conn = crate::raw_connection(&dir.path().join("functions.sqlite3"));
    let listed: i64 = conn
        .query_row(
            "SELECT count(DISTINCT name) FROM pragma_function_list",
            [],
            |row| row.get(0),
        )
        .expect("SQLite lists its functions");

    let undecided = torchsnap_gadget_sql::policy::undecided_functions(&conn)
        .expect("SQLite lists its functions");

    assert!(listed > 100, "{listed} functions");
    assert!(
        undecided.is_empty(),
        "allow or deny these in `torchsnap-gadget-sql`'s `policy.rs`: {undecided:?}"
    );
}

/// A table of 2 000 columns, SQLite's most, opens for the gadget and
/// returns all of them.
#[test]
fn a_table_of_2000_columns_opens_and_a_statement_selects_them() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let columns = (0..2_000)
        .map(|column| format!("c{column} DEFAULT {column}"))
        .collect::<Vec<_>>()
        .join(", ");
    let database = open_migrated(
        &dir,
        &[&format!(
            "CREATE TABLE wide ({columns}); INSERT INTO wide DEFAULT VALUES;"
        )],
    )
    .expect("the wide table is created");

    let rows = run(&database, "SELECT * FROM wide").expect("select every column");

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].len(), 2_000);
    assert_eq!(rows[0][1_999], SqlValue::Integer(1_999));
}

// =========================================================
// Functions SQLite computes in quadratic time
//
// One call of `instr`, `replace` or the two-argument trims runs in time
// that grows with the product of its arguments' lengths, and nothing
// interrupts a call. They are SQLite's own on a gadget's connection: a
// statement given up in one of them keeps its worker until the call
// returns, as any statement SQLite cannot interrupt does
// (`a_loop_free_statement_ends_the_call_at_its_deadline_and_then_ends_itself`).
// =========================================================

#[test]
fn instr_replace_and_trim_are_sqlites_own() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    for name in ["instr", "replace", "trim", "ltrim", "rtrim"] {
        let listed = database.functions_listed(name);
        assert!(!listed.is_empty(), "{name}");
        assert!(
            listed.iter().all(|&(builtin, _)| builtin),
            "{name}: {listed:?}"
        );
    }
}

/// Whether the plan of `query` on a table `named` with an index
/// `named_name` of `column` searches that index.
fn searches_the_index(column: &str, query: &str) -> bool {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_migrated(
        &dir,
        &[&format!(
            "CREATE TABLE named (name TEXT {column}); CREATE INDEX named_name ON named (name);"
        )],
    )
    .expect("the table is created");
    let plan = run(&database, &format!("EXPLAIN QUERY PLAN {query}")).expect("the plan");
    plan.iter().any(|step| {
        matches!(&step[3], SqlValue::Text(detail)
            if detail.starts_with("SEARCH named") && detail.contains("named_name"))
    })
}

/// SQLite's LIKE optimization applies only to its own `like`, and a LIKE
/// that ignores case needs an index that ignores it too.
#[test]
fn a_like_of_a_prefix_searches_an_index_that_ignores_case() {
    assert!(searches_the_index(
        "COLLATE NOCASE",
        "SELECT name FROM named WHERE name LIKE 'abc%'"
    ));
}

#[test]
fn a_glob_of_a_prefix_searches_an_index() {
    assert!(searches_the_index(
        "",
        "SELECT name FROM named WHERE name GLOB 'abc*'"
    ));
}

/// SQLite reports a program past the instruction limit as out of memory,
/// which is not the gadget's memory.
#[test]
fn a_statement_past_the_instruction_limit_says_it_is_too_large() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let cases = (0..13_000)
        .map(|i| format!("WHEN {i} THEN {i}"))
        .collect::<Vec<_>>()
        .join(" ");

    let result = run(
        &open_in(&dir),
        &format!("SELECT CASE length('x') {cases} END"),
    );

    match result {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").starts_with(
                "the statement compiles to more than 16 384 instructions \
                 or needs more memory than SQLite could get"
            ),
            "{error:#}"
        ),
        other => panic!("{other:?}"),
    }
}

/// An insert of `rows` rows into `items`, two instructions a row.
#[cfg(target_os = "macos")]
fn insert_rows(rows: usize) -> String {
    let values = (0..rows)
        .map(|i| format!("('{i}')"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("INSERT INTO items (name) VALUES {values}")
}

/// The instructions `sql` compiles to on a connection without the limit.
#[cfg(target_os = "macos")]
fn instructions(dir: &tempfile::TempDir, sql: &str) -> usize {
    crate::raw_connection(&dir.path().join("storage.sqlite3"))
        .prepare(&format!("EXPLAIN {sql}"))
        .expect("the statement explains")
        .query_map([], |_| Ok(()))
        .expect("the statement explains")
        .count()
}

/// The edge measured on Apple Silicon: the largest program SQLite compiles
/// depends on its allocator, and on the host it is 16 382 instructions.
#[cfg(target_os = "macos")]
#[test]
fn a_statement_below_16_384_instructions_runs_and_one_past_them_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (fits, past) = (insert_rows(8100), insert_rows(8300));
    let (small, large) = (instructions(&dir, &fits), instructions(&dir, &past));
    assert!(small < 16_384, "{small}");
    assert!((16_384..25_000).contains(&large), "{large}");

    let inserted = database.execute(fits, vec![], bounds_in(Duration::from_secs(10)));
    let refused = database.execute(past, vec![], bounds_in(Duration::from_secs(10)));

    assert!(matches!(inserted, Ok(8100)), "{inserted:?}");
    match refused {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").starts_with(
                "the statement compiles to more than 16 384 instructions \
                 or needs more memory than SQLite could get"
            ),
            "{error:#}"
        ),
        other => panic!("{other:?}"),
    }
}

// =========================================================
// Waiting for a lock
// =========================================================

/// Another connection to the same file that holds the write lock until it
/// is dropped or commits.
fn hold_the_write_lock(dir: &tempfile::TempDir) -> rusqlite::Connection {
    let other = crate::raw_connection(&dir.path().join("storage.sqlite3"));
    other
        .execute_batch("BEGIN IMMEDIATE")
        .expect("take the write lock");
    other
}

fn insert_within(
    database: &GuestDatabase,
    bounds: StatementBounds,
) -> Result<usize, GuestSqlError> {
    database.execute(
        "INSERT INTO items (name) VALUES ('waiting')".to_owned(),
        vec![],
        bounds,
    )
}

/// SQLite waits for a lock where nothing else looks at the abort.
#[test]
fn a_statement_waiting_for_a_lock_ends_on_the_abort() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let _lock = hold_the_write_lock(&dir);
    let started = Instant::now();

    let result = insert_within(
        &database,
        StatementBounds {
            abort: Some(Arc::new(AtomicBool::new(true))),
            ..bounds_in(Duration::from_secs(10))
        },
    );

    match result {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("stopped because the gadget was turned off"),
            "{error:#}"
        ),
        other => panic!("not stopped by its abort: {other:?}"),
    }
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_statement_waiting_for_a_lock_ends_at_its_deadline() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let _lock = hold_the_write_lock(&dir);

    let result = insert_within(&database, bounds_in(Duration::from_millis(100)));

    match result {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("ran past the call's time limit"),
            "{error:#}"
        ),
        other => panic!("not stopped by its deadline: {other:?}"),
    }
}

/// The lock goes only once the statement has waited for it, and the
/// statement then gets it.
#[test]
fn a_statement_gets_a_lock_that_is_released_while_it_waits() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (paused_tx, paused) = mpsc::channel();
    let database = Arc::new(open_with_seams(
        &dir,
        WorkerSeams {
            wait: Arc::new(SignalingWait(Mutex::new(paused_tx))),
            ..WorkerSeams::default()
        },
    ));
    let lock = hold_the_write_lock(&dir);
    let waiting = {
        let database = Arc::clone(&database);
        std::thread::spawn(move || insert_within(&database, bounds_in(Duration::from_secs(10))))
    };
    paused
        .recv_timeout(Duration::from_secs(10))
        .expect("the statement never waited for the lock");

    lock.execute_batch("COMMIT").expect("release the lock");

    let inserted = waiting.join().expect("the statement does not panic");
    assert!(matches!(inserted, Ok(1)), "{inserted:?}");
}

#[test]
fn a_gadget_connection_reads_busy_timeout_as_0() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let timeout = run(&open_in(&dir), "PRAGMA busy_timeout").expect("read");

    assert_eq!(timeout, [[SqlValue::Integer(0)]]);
}

/// Times SQLite's own `like` and `glob` over a pattern of `%`, 49 997
/// characters and `b`, just under SQLite's 50 000 bytes for a pattern,
/// against values of `a` of growing length: no match, at every start
/// position the pattern's characters are compared. Run alone and by hand:
/// `cargo test -p torchsnap-storage --lib -- --ignored guest_sql::tests::measure_a_long_pattern`;
/// it writes its report to `sqlmig-like.txt` in the system's temporary
/// directory.
#[test]
#[ignore = "runs for a minute; a measurement, not a check"]
fn measure_a_long_pattern() {
    use std::fmt::Write as _;
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let mut report = String::new();
    for kib in [128, 256, 512] {
        for (operator, wildcard) in [("LIKE", "%"), ("GLOB", "*")] {
            let sql = format!(
                "WITH h(s) AS (SELECT replace(hex(zeroblob({half})), '0', 'a')) \
                 SELECT s {operator} '{wildcard}' || substr(s, 1, 49997) || 'b' FROM h",
                half = kib * 512
            );
            let started = Instant::now();
            let result = database.query(sql, vec![], bounds_in(Duration::from_secs(600)));
            writeln!(
                report,
                "{operator} over {kib} KiB: {:?}, {result:?}",
                started.elapsed()
            )
            .expect("a String takes the text");
        }
    }
    let report_path = std::env::temp_dir().join("sqlmig-like.txt");
    std::fs::write(&report_path, report).expect("write the report");
}

// =========================================================
// What a caller reads of a database that does not answer
// =========================================================

#[test]
fn an_unusable_database_reads_as_no_longer_usable() {
    assert_eq!(
        GuestSqlError::Unusable.to_string(),
        "the gadget's database is no longer usable"
    );
}

/// The kinds that carry no error of their own are reported with the text
/// the gadget reads; a failure keeps its whole chain.
#[test]
fn an_error_for_the_host_keeps_the_text_of_its_kind() {
    let failed = anyhow::anyhow!("no such table").context("run the statement");

    let texts = [
        GuestSqlError::Failed(failed).into_anyhow(),
        GuestSqlError::Unusable.into_anyhow(),
        GuestSqlError::Abandoned { turned_off: true }.into_anyhow(),
        GuestSqlError::OutOfMemory {
            budget: 3 * 1024 * 1024,
        }
        .into_anyhow(),
    ]
    .map(|error| format!("{error:#}"));

    assert_eq!(
        texts,
        [
            "run the statement: no such table",
            "the gadget's database is no longer usable",
            "the statement was stopped because the gadget was turned off",
            "needed more than the 3 MiB of memory its database may use",
        ]
    );
}

/// Sends a job that panics, so the worker ends without any caller having
/// seen it fail, and waits until it has ended.
fn end_the_worker_unseen(database: &GuestDatabase) {
    let job: Job = Box::new(|_conn: &mut Connection, _clock: &Arc<ClockSlot>| {
        panic!("a job fails in the host")
    });
    database
        .jobs
        .as_ref()
        .expect("the queue is open")
        .send(job)
        .expect("the worker runs");
    assert!(database.wait_exited(Duration::from_secs(60)));
}

#[test]
fn a_statement_for_a_worker_that_ended_unseen_finds_the_database_unusable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    end_the_worker_unseen(&database);
    assert!(
        !database.shared.given_up(),
        "nobody has seen the worker fail yet"
    );

    let result = database.execute(
        "INSERT INTO items (name) VALUES ('lost')".to_owned(),
        vec![],
        bounds_in(Duration::from_secs(10)),
    );

    assert!(matches!(result, Err(GuestSqlError::Unusable)), "{result:?}");
    assert!(database.shared.given_up(), "the database is marked");
}

/// An answer that arrived while the caller's last wait ran out is taken,
/// whatever it says: a write that committed is not reported as given up.
#[test]
fn an_answer_that_arrived_at_the_deadline_is_taken_for_a_success_and_a_failure() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let cut = Arc::new(AtomicBool::new(false));
    let past = StatementBounds {
        deadline: Instant::now()
            .checked_sub(ABORT_GRACE + Duration::from_secs(1))
            .expect("the clock has run for a few seconds"),
        max_result_bytes: 0,
        max_value_bytes: 0,
        abort: None,
    };
    let (reply, answer) = mpsc::channel();
    reply.send(Ok(7u8)).expect("the receiver lives");
    reply
        .send(Err(anyhow::anyhow!("a late failure")))
        .expect("the receiver lives");

    let succeeded = database.await_answer(&answer, &past, &cut);
    let failed = database.await_answer(&answer, &past, &cut);

    assert!(matches!(succeeded, Ok(7)), "{succeeded:?}");
    match failed {
        Err(GuestSqlError::Failed(error)) => assert_eq!(error.to_string(), "a late failure"),
        other => panic!("{other:?}"),
    }
    assert!(!database.shared.given_up(), "nothing was given up");
    assert!(!cut.load(Ordering::SeqCst));
}

#[test]
fn giving_a_statement_up_twice_counts_the_worker_once() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (given_up, changes) = listened();
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::clone(&given_up),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");
    let cut = Arc::new(AtomicBool::new(false));

    let first = database.abandon(&cut, false);
    let second = database.abandon(&cut, true);

    assert!(
        matches!(first, GuestSqlError::Abandoned { turned_off: false }),
        "{first:?}"
    );
    assert!(
        matches!(second, GuestSqlError::Abandoned { turned_off: true }),
        "{second:?}"
    );
    assert!(cut.load(Ordering::SeqCst));
    assert_eq!(given_up.running(), 1);
    assert_eq!(changes.try_recv(), Ok(GivenUpChange::Running));
    assert!(changes.try_recv().is_err(), "the second one told nobody");
}

#[test]
fn giving_up_a_job_of_a_worker_that_ended_unseen_marks_the_database_unusable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (given_up, changes) = listened();
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![ITEMS.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::clone(&given_up),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");
    end_the_worker_unseen(&database);
    let cut = Arc::new(AtomicBool::new(false));

    let abandoned = database.abandon(&cut, false);

    assert!(
        matches!(abandoned, GuestSqlError::Unusable),
        "{abandoned:?}"
    );
    assert!(database.shared.unusable.load(Ordering::SeqCst));
    assert!(!cut.load(Ordering::SeqCst), "there is no job left to cut");
    assert_eq!(given_up.running(), 0);
    assert!(changes.try_recv().is_err());
}

/// A statement that outlasts the call is given up for its time, so its
/// message tells an author where work that grows with the database goes.
#[test]
fn a_statement_given_up_for_its_time_points_to_the_migration() {
    let text = GuestSqlError::Abandoned { turned_off: false }.to_string();

    assert!(text.contains("ran past the call's time limit"), "{text}");
    assert!(text.contains("migration"), "{text}");
}

/// A turn-off is no reason to mention migrations.
#[test]
fn a_statement_stopped_by_a_turn_off_does_not_mention_the_migration() {
    let text = GuestSqlError::Abandoned { turned_off: true }.to_string();

    assert!(!text.contains("migration"), "{text}");
}

// =========================================================
// Text without a statement
// =========================================================

/// The texts that hold no statement.
const BLANK: [&str; 5] = ["", "   ", "-- nothing\n", "/* nothing */", ";;;"];

/// The whole chain of a failed call, as the gadget's error carries it.
#[track_caller]
fn failure_text<T: std::fmt::Debug>(result: Result<T, GuestSqlError>) -> String {
    match result {
        Err(GuestSqlError::Failed(error)) => format!("{error:#}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn running_a_text_without_a_statement_is_a_misuse() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = open_in(&dir);
    let misuse =
        "bad parameter or other API misuse: Error code 21: bad parameter or other API misuse";

    for sql in BLANK {
        let executed = database.execute(sql.to_owned(), vec![], bounds_in(Duration::from_secs(10)));
        let queried = database.query(sql.to_owned(), vec![], bounds_in(Duration::from_secs(10)));

        assert_eq!(
            failure_text(executed),
            format!("execute SQL statement: {misuse}"),
            "{sql:?}"
        );
        assert_eq!(
            failure_text(queried),
            format!("read result row: {misuse}"),
            "{sql:?}"
        );
    }
}

#[test]
fn a_text_without_a_statement_refuses_parameters() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = open_in(&dir);
    let params = vec![SqlValue::from("x")];
    let wrong = "Wrong number of parameters passed to query. Got 1, needed 0";

    for sql in BLANK {
        let bounds = bounds_in(Duration::from_secs(10));
        let executed = database.execute(sql.to_owned(), params.clone(), bounds.clone());
        let queried = database.query(sql.to_owned(), params.clone(), bounds);

        assert_eq!(
            failure_text(executed),
            format!("execute SQL statement: {wrong}"),
            "{sql:?}"
        );
        assert_eq!(
            failure_text(queried),
            format!("execute SQL query: {wrong}"),
            "{sql:?}"
        );
    }
}

// =========================================================
// Hooks on a connection at its memory budget
// =========================================================

/// A gadget's connection opened on this thread, with what it allocates
/// charged to the returned owner until the returned charge drops.
fn charged_connection(
    dir: &tempfile::TempDir,
) -> (Connection, Arc<alloc::Owner>, alloc::ThreadCharge) {
    alloc::ensure_installed().expect("the memory bound installs");
    let owner = alloc::Owner::new(8 * 1024 * 1024);
    let charge = alloc::charge_thread_to(Arc::clone(&owner));
    let mut conn = crate::sql_storage::open_confined(&dir.path().join("storage.sqlite3"))
        .expect("open the database");
    torchsnap_gadget_sql::restrict(&mut conn).expect("put the gadget's rules on it");
    (conn, owner, charge)
}

/// A guard on `conn` with a cut and a clock of its own, as a statement of a
/// gadget gets them.
fn guard_on<'conn>(
    conn: &'conn mut Connection,
    bounds: &StatementBounds,
) -> anyhow::Result<BoundsGuard<'conn>> {
    let cut = Arc::default();
    let clock = Arc::default();
    let guest = GuestStatement {
        cut: &cut,
        clock: &clock,
    };
    BoundsGuard::install(conn, bounds, guest)
}

/// Runs `work` while the owner has no byte of its budget left.
fn with_a_spent_budget<T>(owner: &alloc::Owner, work: impl FnOnce() -> T) -> T {
    let room = owner.budget() - owner.used();
    owner.hold(room);
    let result = work();
    owner.unhold(room);
    result
}

/// The work takes whatever the switch to the host's authorizer set free, so
/// switching back succeeds only if it needs no memory of its own.
#[test]
fn work_as_the_host_at_a_spent_budget_leaves_the_allowlists_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut conn, owner, _charge) = charged_connection(&dir);

    let (worked, freed) = with_a_spent_budget(&owner, || {
        let mut freed = 0;
        let worked = torchsnap_gadget_sql::size::as_host(&mut conn, |_| {
            freed = owner.budget() - owner.used();
            owner.hold(freed);
            Ok(())
        });
        (worked, freed)
    });
    owner.unhold(freed);

    worked.expect("putting the allowlists back needs no memory");
    let refused = conn
        .execute_batch("PRAGMA cache_size = 100000")
        .expect_err("the allowlists refuse the pragma");
    assert!(refused.to_string().contains("not authorized"), "{refused}");
}

#[test]
fn a_statement_s_deadline_needs_no_memory_after_the_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut conn, owner, _charge) = charged_connection(&dir);
    let bounds = bounds_in(Duration::from_secs(10));
    drop(guard_on(&mut conn, &bounds).expect("the first guard"));

    let again = with_a_spent_budget(&owner, || guard_on(&mut conn, &bounds).map(drop));

    again.expect("the next guard");
}

#[test]
fn a_dropped_guard_leaves_no_deadline_behind() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut conn, _owner, _charge) = charged_connection(&dir);
    let passed = bounds_in(Duration::ZERO);
    drop(guard_on(&mut conn, &passed).expect("the guard"));

    // Far more instructions than lie between two looks at the clock.
    conn.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100000) \
         SELECT sum(i) FROM n",
    )
    .expect("nothing interrupts the statement");
}

// =========================================================
// The bounds of a statement
// =========================================================

/// Bounds with `max_result_bytes` as the cap on values and results.
fn capped_at(max_result_bytes: usize) -> StatementBounds {
    StatementBounds {
        max_result_bytes,
        max_value_bytes: max_result_bytes,
        ..bounds_in(Duration::from_secs(10))
    }
}

fn query_capped(
    database: &GuestDatabase,
    sql: &str,
    max_result_bytes: usize,
) -> Result<Vec<Vec<SqlValue>>, GuestSqlError> {
    database.query(sql.to_owned(), vec![], capped_at(max_result_bytes))
}

fn assert_failed_with<T: std::fmt::Debug>(result: Result<T, GuestSqlError>, text: &str) {
    match result {
        Err(GuestSqlError::Failed(error)) => {
            assert!(format!("{error:#}").contains(text), "{error:#}");
        }
        other => panic!("expected {text:?}, got {other:?}"),
    }
}

#[test]
fn a_result_may_be_larger_than_its_longest_value() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let query = |sql: &str| {
        let bounds = StatementBounds {
            max_value_bytes: 1024,
            ..capped_at(64 * 1024)
        };
        database.query(sql.to_owned(), vec![], bounds)
    };

    let rows = query(
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 10) \
         SELECT zeroblob(1000) FROM c",
    )
    .expect("the rows fit the result");
    let value = query("SELECT zeroblob(2000)");

    assert_eq!(rows.len(), 10);
    assert_failed_with(value, "too big");
}

/// An integer takes as much room in a row as any value, so a result of
/// integers only is no smaller than its cells.
#[test]
fn many_small_rows_count_with_the_room_their_cells_take() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let numbers = |rows: usize| {
        format!(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT {rows}) \
             SELECT x FROM c"
        )
    };

    let fits = query_capped(&database, &numbers(1_000), 64 * 1024).expect("the rows fit");
    let too_many = query_capped(&database, &numbers(1_500), 64 * 1024);

    assert_eq!(fits.len(), 1_000);
    assert_failed_with(too_many, "larger than 65536 bytes");
}

#[test]
fn a_value_over_the_cap_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let result = query_capped(&open_in(&dir), "SELECT zeroblob(2000000)", 1 << 20);

    assert_failed_with(result, "too big");
}

/// The value limit applies to what a gadget reads as well: a value stored
/// under a larger cap cannot be read back under a smaller one.
#[test]
fn a_stored_value_over_the_cap_cannot_be_read() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database
        .execute(
            "INSERT INTO items (name) VALUES (?)".to_owned(),
            vec![SqlValue::Text("n".repeat(200_000))],
            capped_at(256 << 10),
        )
        .expect("store a 200 kB value");

    let result = query_capped(&database, "SELECT name FROM items", 128 << 10);

    assert_failed_with(result, "too big");
}

#[test]
fn a_statement_with_more_than_2000_columns_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let columns = vec!["1"; 2_001].join(", ");

    let result = run(&open_in(&dir), &format!("SELECT {columns}"));

    assert_failed_with(result, "too many columns");
}

/// A variadic call does as much work as its arguments, so a gadget's
/// statement gets fewer of them than SQLite allows.
#[test]
fn a_function_call_takes_at_most_127_arguments() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let call = |arguments: usize| format!("SELECT max({})", vec!["1"; arguments].join(", "));

    run(&database, &call(127)).expect("127 arguments are allowed");
    let refused = run(&database, &call(128));

    assert_failed_with(refused, "too many arguments on function max");
}

#[test]
fn without_an_open_transaction_the_rollback_changes_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    insert(&database, "committed");

    let rolled_back = database
        .rollback_open_transaction()
        .expect("nothing to roll back is no error");

    assert!(!rolled_back, "no transaction was open");
    assert_eq!(count(&database), [[SqlValue::Integer(1)]]);
}

#[test]
fn a_dropped_guard_puts_the_connection_s_limits_back() {
    use rusqlite::limits::Limit;

    let dir = tempfile::tempdir().expect("tempdir");
    let (mut conn, _owner, _charge) = charged_connection(&dir);
    let limits_of = |conn: &Connection| {
        [
            Limit::SQLITE_LIMIT_LENGTH,
            Limit::SQLITE_LIMIT_SQL_LENGTH,
            Limit::SQLITE_LIMIT_COLUMN,
            Limit::SQLITE_LIMIT_FUNCTION_ARG,
            Limit::SQLITE_LIMIT_VDBE_OP,
        ]
        .map(|limit| conn.limit(limit).expect("read the limit"))
    };
    let before = limits_of(&conn);

    let guard = guard_on(&mut conn, &capped_at(4096)).expect("the guard");
    let during = limits_of(&guard);
    drop(guard);

    assert_ne!(during, before);
    assert_eq!(limits_of(&conn), before);
}

/// The host's own stores have `blake3`; a gadget's database does not.
#[test]
fn a_gadget_database_knows_no_blake3_function() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let error = open_error(&dir, &["SELECT blake3('text');"]);

    assert!(error.contains("no such function: blake3"), "{error}");
}

// =========================================================
// A full-text index a gadget maintains itself
//
// A gadget that indexes a table of its own keeps the index in step with
// triggers and gives it FTS5's commands, which are inserts into the index
// table. These tests hold what the connection lets such a gadget do.
// =========================================================

/// One table, an index over it and the triggers that keep the two in step.
const INDEXED_ENTRIES: &str = "
    CREATE TABLE entries (seq INTEGER PRIMARY KEY, body TEXT NOT NULL);
    CREATE VIRTUAL TABLE entry_words USING fts5 (body, content = 'entries', content_rowid = 'seq');
    CREATE TRIGGER entries_inserted AFTER INSERT ON entries BEGIN
      INSERT INTO entry_words (rowid, body) VALUES (new.seq, new.body);
    END;
    CREATE TRIGGER entries_deleted AFTER DELETE ON entries BEGIN
      INSERT INTO entry_words (entry_words, rowid, body) VALUES ('delete', old.seq, old.body);
    END;
    CREATE TRIGGER entries_renumbered AFTER UPDATE OF seq ON entries BEGIN
      INSERT INTO entry_words (entry_words, rowid, body) VALUES ('delete', old.seq, old.body);
      INSERT INTO entry_words (rowid, body) VALUES (new.seq, new.body);
    END;";

/// A word in a script no other text of these tests has. FTS5 stores a term
/// without the beginning it shares with the term before it, so the bytes of
/// an ordinary word can be missing from a file that holds the word.
const MARKER: &str = "жщю";

fn open_entries(dir: &tempfile::TempDir, limits: DatabaseLimits) -> GuestDatabase {
    GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![INDEXED_ENTRIES.to_owned()],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        limits,
    )
    .expect("open the database")
}

fn change(database: &GuestDatabase, sql: &str) -> Result<usize, GuestSqlError> {
    database.execute(sql.to_owned(), vec![], bounds_in(Duration::from_secs(10)))
}

fn add_entries(database: &GuestDatabase, bodies: &[&str]) {
    for body in bodies {
        database
            .execute(
                "INSERT INTO entries (body) VALUES (?)".to_owned(),
                vec![SqlValue::from(*body)],
                bounds_in(Duration::from_secs(10)),
            )
            .expect("add an entry");
    }
}

/// The numbers of the entries the index finds for `term`.
fn found(database: &GuestDatabase, term: &str) -> Vec<Vec<SqlValue>> {
    run(
        database,
        &format!(
            "SELECT rowid FROM entry_words WHERE entry_words MATCH '\"{term}\"' ORDER BY rowid"
        ),
    )
    .expect("search")
}

/// FTS5's own check, which with `rank` 1 also compares the index with the
/// table it indexes.
fn assert_index_matches_the_table(database: &GuestDatabase) {
    change(
        database,
        "INSERT INTO entry_words (entry_words, rank) VALUES ('integrity-check', 1)",
    )
    .expect("the index matches the table");
}

/// Empties the table and the index without the delete trigger running for
/// each row, and puts the trigger back as the schema has it.
fn clear_past_the_trigger(database: &GuestDatabase) {
    let rows = run(
        database,
        "SELECT sql FROM sqlite_schema WHERE type = 'trigger' AND name = 'entries_deleted'",
    )
    .expect("read the trigger");
    let [SqlValue::Text(trigger)] = rows[0].as_slice() else {
        panic!("{rows:?}");
    };
    for statement in [
        "DROP TRIGGER entries_deleted",
        "INSERT INTO entry_words (entry_words) VALUES ('delete-all')",
        "DELETE FROM entries",
        trigger,
    ] {
        change(database, statement).unwrap_or_else(|error| panic!("{statement}: {error:?}"));
    }
}

#[test]
fn a_gadget_clears_an_indexed_table_past_its_delete_trigger_in_one_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_entries(&dir, DatabaseLimits::GADGET);
    add_entries(&database, &["alpha one", "beta two"]);

    let transaction = database
        .begin(
            TransactionMode::Immediate,
            bounds_in(Duration::from_secs(10)),
        )
        .expect("begin");
    clear_past_the_trigger(&database);
    database
        .commit(transaction, bounds_in(Duration::from_secs(10)))
        .expect("commit");

    assert_index_matches_the_table(&database);
    assert_eq!(found(&database, "alpha"), Vec::<Vec<SqlValue>>::new());

    // The trigger is back: a row deleted by itself leaves the index too.
    add_entries(&database, &["gamma", "delta"]);
    change(&database, "DELETE FROM entries WHERE body = 'gamma'").expect("delete");
    assert_index_matches_the_table(&database);
}

#[test]
fn a_rolled_back_clear_leaves_rows_index_and_trigger_as_they_were() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_entries(&dir, DatabaseLimits::GADGET);
    add_entries(&database, &["alpha one", "beta two"]);
    let schema = "SELECT type, name, sql FROM sqlite_schema ORDER BY name";
    let schema_before = run(&database, schema).expect("read the schema");

    let transaction = database
        .begin(
            TransactionMode::Immediate,
            bounds_in(Duration::from_secs(10)),
        )
        .expect("begin");
    clear_past_the_trigger(&database);
    database
        .rollback(transaction, bounds_in(Duration::from_secs(10)))
        .expect("roll back");

    assert_eq!(
        run(&database, "SELECT seq, body FROM entries ORDER BY seq").expect("read"),
        [
            [SqlValue::Integer(1), SqlValue::from("alpha one")],
            [SqlValue::Integer(2), SqlValue::from("beta two")],
        ]
    );
    assert_eq!(found(&database, "alpha"), [[SqlValue::Integer(1)]]);
    assert_eq!(
        run(&database, schema).expect("read the schema"),
        schema_before
    );
    assert_index_matches_the_table(&database);
}

/// Whether the database file or its WAL holds the bytes of [`MARKER`].
fn files_hold_the_marker(dir: &tempfile::TempDir) -> bool {
    ["storage.sqlite3", "storage.sqlite3-wal"]
        .iter()
        .any(|name| {
            std::fs::read(dir.path().join(name))
                .expect("read the file")
                .windows(MARKER.len())
                .any(|window| window == MARKER.as_bytes())
        })
}

/// A deleted row stays in the index until its part of the index is merged,
/// and `VACUUM` alone copies it along.
#[test]
fn a_deleted_rows_words_leave_the_file_with_optimize_and_vacuum() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_entries(&dir, DatabaseLimits::GADGET);
    add_entries(&database, &[&format!("abcdefg {MARKER} hijklmn"), "kept"]);
    assert!(files_hold_the_marker(&dir), "the marker is written");

    change(&database, "DELETE FROM entries WHERE seq = 1").expect("delete");
    change(
        &database,
        "INSERT INTO entry_words (entry_words) VALUES ('optimize')",
    )
    .expect("optimize");
    database
        .vacuum(bounds_in(Duration::from_secs(10)))
        .expect("the VACUUM runs");

    assert!(!files_hold_the_marker(&dir));
    assert_eq!(found(&database, "kept"), [[SqlValue::Integer(2)]]);
}

/// `optimize` writes the merged index before it frees the old one, so at the
/// bound there is no room for it. `VACUUM` still runs there.
#[test]
fn optimize_fails_as_full_at_the_bound_where_vacuum_still_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_entries(&dir, DatabaseLimits::GADGET);
    change(
        &database,
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 200) \
         INSERT INTO entries (body) SELECT replace(hex(randomblob(300)), 'A', ' ') FROM c",
    )
    .expect("index 200 entries");
    // Deleted before the bound is set: a delete adds pages to the index as
    // well, and how many depends on the random text.
    change(&database, "DELETE FROM entries WHERE seq <= 2").expect("delete");
    let file_bytes = database.database_bytes().expect("the size");
    drop(database);
    // Room for a hundredth more, far less than a second copy of the index.
    let database = open_entries(
        &dir,
        DatabaseLimits {
            max_bytes: file_bytes + file_bytes / 100,
            ..DatabaseLimits::GADGET
        },
    );

    let optimized = change(
        &database,
        "INSERT INTO entry_words (entry_words) VALUES ('optimize')",
    );

    assert!(
        matches!(&optimized, Err(GuestSqlError::Failed(error))
            if format!("{error:#}").contains("database or disk is full")),
        "{optimized:?}"
    );
    database
        .vacuum(bounds_in(Duration::from_secs(10)))
        .expect("the VACUUM runs");
    add_entries(&database, &["written after"]);
    assert_eq!(found(&database, "after"), [[SqlValue::Integer(201)]]);
    assert_index_matches_the_table(&database);
}

// =========================================================
// Overwriting a deleted row's words
//
// FTS5's `secure-delete` setting takes a row's words out of the index at the
// delete itself. It is slow, so a gadget turns it on for one change and off
// again.
// =========================================================

/// Writes the log back into the database file and empties it, which SQLite
/// otherwise does in its own time.
fn checkpoint(dir: &tempfile::TempDir) {
    let busy: i64 = crate::sql_storage::raw_connection(&dir.path().join("storage.sqlite3"))
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
        .expect("checkpoint");
    assert_eq!(busy, 0, "the checkpoint ran");
}

fn overwriting(database: &GuestDatabase, on: bool) {
    change(
        database,
        &format!(
            "INSERT INTO entry_words (entry_words, rank) VALUES ('secure-delete', {})",
            u8::from(on)
        ),
    )
    .expect("set the switch");
}

fn begin_immediate(database: &GuestDatabase) -> TransactionId {
    database
        .begin(
            TransactionMode::Immediate,
            bounds_in(Duration::from_secs(10)),
        )
        .expect("begin")
}

/// Runs `statement` in a transaction with the switch on, and off again
/// before the commit.
fn overwrite_with(database: &GuestDatabase, statement: &str) {
    let transaction = begin_immediate(database);
    overwriting(database, true);
    change(database, statement).expect("the change runs");
    overwriting(database, false);
    database
        .commit(transaction, bounds_in(Duration::from_secs(10)))
        .expect("commit");
}

/// A database whose entry 2 holds [`MARKER`] between two entries without it.
fn open_marked_entries(dir: &tempfile::TempDir) -> GuestDatabase {
    let database = open_entries(dir, DatabaseLimits::GADGET);
    add_entries(
        &database,
        &["first", &format!("abcdefg {MARKER} hijklmn"), "kept"],
    );
    checkpoint(dir);
    assert!(files_hold_the_marker(dir), "the marker is written");
    database
}

#[test]
fn a_row_deleted_with_the_switch_on_leaves_no_words_in_the_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_marked_entries(&dir);

    overwrite_with(&database, "DELETE FROM entries WHERE seq = 2");
    checkpoint(&dir);

    assert!(!files_hold_the_marker(&dir));
    assert_index_matches_the_table(&database);
}

/// An index that only answers terms of one word can leave out their positions.
#[test]
fn an_index_without_positions_overwrites_a_deleted_rows_words_too() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let full = "content_rowid = 'seq');";
    let migration = INDEXED_ENTRIES.replace(
        full,
        "content_rowid = 'seq', detail = none, columnsize = 0);",
    );
    assert_ne!(migration, INDEXED_ENTRIES, "the options were added");
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec![migration],
        bounds_in(Duration::from_secs(10)),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database");
    add_entries(
        &database,
        &["first", &format!("abcdefg {MARKER} hijklmn"), "kept"],
    );
    checkpoint(&dir);
    assert!(files_hold_the_marker(&dir), "the marker is written");

    overwrite_with(&database, "DELETE FROM entries WHERE seq = 2");
    checkpoint(&dir);

    assert!(!files_hold_the_marker(&dir));
    assert_index_matches_the_table(&database);
}

#[test]
fn a_row_that_got_a_new_number_with_the_switch_on_leaves_no_words_either() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_marked_entries(&dir);

    overwrite_with(&database, "UPDATE entries SET seq = 4 WHERE seq = 2");
    overwrite_with(&database, "DELETE FROM entries WHERE seq = 4");
    checkpoint(&dir);

    assert!(!files_hold_the_marker(&dir));
}

#[test]
fn a_delete_after_the_switch_is_off_leaves_the_words_in_the_index() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_marked_entries(&dir);
    overwrite_with(&database, "DELETE FROM entries WHERE seq = 1");

    change(&database, "DELETE FROM entries WHERE seq = 2").expect("delete");
    checkpoint(&dir);

    assert!(files_hold_the_marker(&dir));
}

/// A rollback restores the stored setting, but the open index keeps the
/// switch on until it is set off once more.
#[test]
fn the_switch_of_a_rolled_back_change_is_set_off_outside_the_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_marked_entries(&dir);
    let transaction = begin_immediate(&database);
    overwriting(&database, true);
    change(&database, "DELETE FROM entries WHERE seq = 1").expect("delete");
    database
        .rollback(transaction, bounds_in(Duration::from_secs(10)))
        .expect("roll back");
    overwriting(&database, false);

    change(&database, "DELETE FROM entries WHERE seq = 2").expect("delete");
    checkpoint(&dir);

    assert!(files_hold_the_marker(&dir));
}

/// The SDK passes a list to a query as a JSON text that `json_each` reads,
/// which the rules of a gadget's connection allow.
#[test]
fn a_query_reads_a_json_list_as_the_ids_of_an_in() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    database
        .execute(
            "INSERT INTO items VALUES (1, 'a'), (2, 'b'), (3, 'c')".to_owned(),
            vec![],
            bounds_in(Duration::from_secs(10)),
        )
        .expect("insert the items");

    let rows = database
        .query(
            "SELECT name FROM items WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY id"
                .to_owned(),
            vec![SqlValue::Text("[1,3]".to_owned())],
            bounds_in(Duration::from_secs(10)),
        )
        .expect("read the items");

    assert_eq!(
        rows,
        [
            [SqlValue::Text("a".to_owned())],
            [SqlValue::Text("c".to_owned())]
        ]
    );
}
