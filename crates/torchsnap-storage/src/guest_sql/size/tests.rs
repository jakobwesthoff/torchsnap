// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::sql_storage::raw_connection;
use crate::{DatabaseLimits, GuestDatabase, GuestSqlError, SqlStorage, SqlValue, StatementBounds};

const MIB: u64 = 1024 * 1024;

/// The size most tests bound a database at. They write it full or past it,
/// so it is small, and the schema's own pages still leave most of it free.
const BOUND: u64 = MIB / 4;

/// A plain table and an FTS5 index, both of which the tests fill.
const SCHEMA: &str = "CREATE TABLE blobs (id INTEGER PRIMARY KEY, v BLOB NOT NULL);
                      CREATE VIRTUAL TABLE notes USING fts5(body);";

/// Limits whose file bound a test fills in a fraction of a second.
fn small(max_bytes: u64) -> DatabaseLimits {
    DatabaseLimits {
        max_bytes,
        ..DatabaseLimits::GADGET
    }
}

fn roomy() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    }
}

fn db_path(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("storage.sqlite3")
}

fn open_with(path: &Path, migrations: &[&str], limits: DatabaseLimits) -> GuestDatabase {
    GuestDatabase::open(
        path,
        migrations.iter().map(|sql| (*sql).to_owned()).collect(),
        roomy(),
        Arc::default(),
        limits,
    )
    .expect("open the database")
}

fn execute(database: &GuestDatabase, sql: &str) -> Result<usize, GuestSqlError> {
    database.execute(sql.to_owned(), vec![], roomy())
}

fn count(database: &GuestDatabase, table: &str) -> i64 {
    let rows = database
        .query(format!("SELECT count(*) FROM {table}"), vec![], roomy())
        .expect("count the rows");
    match rows[0][0] {
        SqlValue::Integer(count) => count,
        ref other => panic!("a count is an integer, not {other:?}"),
    }
}

/// Whether `result` failed with SQLite's text for a write past the bound.
fn is_full<T>(result: &Result<T, GuestSqlError>) -> bool {
    matches!(result, Err(GuestSqlError::Failed(error))
        if format!("{error:#}").contains("database or disk is full"))
}

/// Inserts 16 KiB rows into `blobs` until the bound refuses one, then
/// 256-byte rows into the pages left, and returns how many rows went in.
/// More rows than `max_bytes` can hold fail the test: the bound did not
/// refuse.
fn fill(database: &GuestDatabase, max_bytes: u64) -> usize {
    let mut inserted_rows = 0;
    for (size, room) in [(16384, 16 * 1024), (256, 256)] {
        let rows = usize::try_from(2 * max_bytes / room).expect("a small count");
        let refused = (0..rows).find(|_| {
            let result = execute(
                database,
                &format!("INSERT INTO blobs (v) VALUES (randomblob({size}))"),
            );
            if is_full(&result) {
                return true;
            }
            result.expect("an insert below the bound works");
            false
        });
        let Some(inserted) = refused else {
            panic!("{rows} rows of {size} bytes went into a database bounded at {max_bytes} bytes");
        };
        inserted_rows += inserted;
    }
    inserted_rows
}

// =========================================================
// The bound
// =========================================================

#[test]
fn a_write_past_the_bound_fails_as_full_and_the_database_stays_usable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));

    let inserted = fill(&database, BOUND);

    assert!(inserted > 0, "the first row already failed");
    assert_eq!(
        count(&database, "blobs"),
        i64::try_from(inserted).expect("small")
    );
    execute(
        &database,
        "UPDATE blobs SET v = zeroblob(16384) WHERE id = 1",
    )
    .expect("an update in place needs no new page");
}

#[test]
fn a_database_that_reached_its_bound_refuses_the_first_growing_write_after_a_reopen() {
    let dir = tempfile::tempdir().expect("create temp dir");
    fill(&open_with(&db_path(&dir), &[SCHEMA], small(BOUND)), BOUND);

    let reopened = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    let grown = execute(
        &reopened,
        "INSERT INTO blobs (v) VALUES (randomblob(16384))",
    );

    assert!(is_full(&grown), "{grown:?}");
}

#[test]
fn the_gadget_cannot_raise_or_change_the_bounds() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));

    for pragma in [
        "PRAGMA max_page_count = 4294967294",
        "PRAGMA main.max_page_count = 4294967294",
        "PRAGMA temp.max_page_count = 4294967294",
        "PRAGMA journal_size_limit = -1",
    ] {
        let refused = execute(&database, pragma);
        assert!(
            matches!(&refused, Err(GuestSqlError::Failed(error))
                if format!("{error:#}").contains("not authorized")),
            "{pragma}: {refused:?}"
        );
    }
}

#[test]
fn a_temporary_table_stops_at_the_bound_of_its_own() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    execute(&database, "CREATE TEMP TABLE scratch (v BLOB)").expect("create a temp table");

    let refused = (0..32).find_map(|_| {
        let result = execute(&database, "INSERT INTO scratch VALUES (randomblob(16384))");
        is_full(&result).then_some(())
    });

    assert!(
        refused.is_some(),
        "twice the bound went into the temporary table"
    );
}

/// The temporary schema takes the connection's default page size whatever
/// the file's is, so each schema's bound is computed from its own.
#[test]
fn each_schema_is_bounded_in_bytes_by_its_own_page_size() {
    let dir = tempfile::tempdir().expect("create temp dir");
    raw_connection(&db_path(&dir))
        .execute_batch("PRAGMA page_size = 8192; CREATE TABLE early (x);")
        .expect("write a file with 8 KiB pages");

    let bounds = open_with(&db_path(&dir), &[SCHEMA], small(BOUND)).size_bounds();

    assert_eq!(bounds.main_page_size, 8192);
    assert_eq!(bounds.main_pages * bounds.main_page_size, BOUND);
    assert_eq!(bounds.temp_page_size, 4096);
    assert_eq!(bounds.temp_pages * bounds.temp_page_size, BOUND);
}

#[test]
fn a_gadget_database_opens_with_the_gadget_limits() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let bounds = open_with(&db_path(&dir), &[SCHEMA], DatabaseLimits::GADGET).size_bounds();

    assert_eq!(
        bounds,
        super::SizeBounds {
            main_pages: 65536,
            main_page_size: 4096,
            temp_pages: 65536,
            temp_page_size: 4096,
            wal_limit: 16 * 1024 * 1024,
        }
    );
}

/// SQLite's own largest page count, which a connection has when nobody set
/// a bound.
const NO_BOUND: i64 = 4_294_967_294;

#[test]
fn a_host_store_has_no_size_bound() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let store = SqlStorage::open(
        dir.path().join("host.sqlite3"),
        &["CREATE TABLE t (v BLOB);"],
    )
    .expect("open a host store");

    let bound = |pragma: &str| {
        store
            .query_map(pragma, &[], |row| match row.columns() {
                [SqlValue::Integer(pages)] => Ok(*pages),
                other => anyhow::bail!("a page count is one integer, not {other:?}"),
            })
            .expect("read the bound")
    };

    assert_eq!(bound("PRAGMA main.max_page_count"), [NO_BOUND]);
    assert_eq!(bound("PRAGMA temp.max_page_count"), [NO_BOUND]);
}

// =========================================================
// A database that is already larger
// =========================================================

#[test]
fn a_database_larger_than_the_bound_keeps_its_rows_and_takes_no_new_page() {
    let dir = tempfile::tempdir().expect("create temp dir");
    raw_connection(&db_path(&dir))
        .execute_batch(
            "CREATE TABLE blobs (id INTEGER PRIMARY KEY, v BLOB NOT NULL);
             WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 32)
             INSERT INTO blobs (v) SELECT randomblob(16384) FROM c;
             PRAGMA user_version = 1;",
        )
        .expect("write twice the bound without a bound, its one migration run");

    let database = open_with(
        &db_path(&dir),
        &["CREATE TABLE blobs (id INTEGER PRIMARY KEY, v BLOB NOT NULL);"],
        small(BOUND),
    );
    let grown = execute(
        &database,
        "INSERT INTO blobs (v) VALUES (randomblob(16384))",
    );

    assert_eq!(count(&database, "blobs"), 32);
    assert!(is_full(&grown), "{grown:?}");
}

#[test]
fn rows_deleted_from_a_plain_table_at_the_bound_make_room_for_new_ones() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    fill(&database, BOUND);

    execute(&database, "DELETE FROM blobs WHERE id % 2 = 0").expect("a delete frees pages");

    execute(
        &database,
        "INSERT INTO blobs (v) VALUES (randomblob(16384))",
    )
    .expect("the freed pages take a new row");
}

/// FTS5 writes the deletion of a row as an entry of its own, which needs
/// new pages.
#[test]
fn deleting_many_rows_of_an_fts5_index_at_the_bound_fails_as_full() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    execute(
        &database,
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 125) \
         INSERT INTO notes (body) SELECT replace(hex(randomblob(300)), 'A', ' ') FROM c",
    )
    .expect("index 125 notes");
    fill(&database, BOUND);

    let deleted = execute(&database, "DELETE FROM notes WHERE rowid % 10 = 0");

    assert!(is_full(&deleted), "{deleted:?}");
    assert_eq!(count(&database, "notes"), 125);
}

// =========================================================
// What a refused write does to the gadget's transaction
// =========================================================

/// What SQLite's rollback of the gadget's transaction adds to the error of
/// the write that caused it.
const ROLLED_BACK: &str = "the statement failed and SQLite rolled the transaction back";

/// Writes 16 KiB rows until the bound refuses one, and returns that one's
/// error.
fn write_until_full(database: &GuestDatabase) -> GuestSqlError {
    (0..32)
        .find_map(|_| {
            let result = execute(database, "INSERT INTO blobs (v) VALUES (randomblob(16384))");
            is_full(&result).then(|| result.expect_err("a full write failed"))
        })
        .expect("twice the bound went into the database")
}

/// A single-row insert has no statement journal, so SQLite rolls back the
/// whole transaction. The full write says so, the gadget's next write is
/// refused instead of running outside the transaction, and its `COMMIT`
/// fails with the reason and ends the transaction.
#[test]
fn a_single_row_write_past_the_bound_ends_the_gadget_s_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    execute(&database, "BEGIN").expect("begin");
    execute(&database, "INSERT INTO blobs (v) VALUES (x'01')").expect("an early row");

    let full = write_until_full(&database);
    let next = execute(&database, "INSERT INTO blobs (v) VALUES (x'02')");
    let commit = execute(&database, "COMMIT");

    assert!(full.to_string().contains(ROLLED_BACK), "{full}");
    assert!(
        matches!(&next, Err(error) if error.to_string().contains("end it with ROLLBACK")),
        "{next:?}"
    );
    assert!(
        matches!(&commit, Err(error) if error.to_string().contains("nothing was committed")),
        "{commit:?}"
    );
    assert_eq!(count(&database, "blobs"), 0);
}

/// The same for a transaction the gadget holds as a resource, which its
/// rollback ends.
#[test]
fn a_single_row_write_past_the_bound_ends_a_transaction_resource() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    let transaction = database
        .begin(crate::TransactionMode::Immediate, roomy())
        .expect("begin");
    execute(&database, "INSERT INTO blobs (v) VALUES (x'01')").expect("an early row");

    let full = write_until_full(&database);
    let next = execute(&database, "INSERT INTO blobs (v) VALUES (x'02')");
    database
        .rollback(transaction, roomy())
        .expect("the rollback ends it");

    assert!(full.to_string().contains(ROLLED_BACK), "{full}");
    assert!(
        matches!(&next, Err(error) if error.to_string().contains("end it with its rollback")),
        "{next:?}"
    );
    assert_eq!(count(&database, "blobs"), 0);
}

/// A statement that writes many rows into a table with a constraint keeps
/// a statement journal, so SQLite rolls back that statement alone.
#[test]
fn a_many_row_write_past_the_bound_fails_alone_and_the_transaction_goes_on() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&db_path(&dir), &[SCHEMA], small(BOUND));
    execute(&database, "BEGIN").expect("begin");
    execute(&database, "INSERT INTO blobs (v) VALUES (x'01')").expect("an early row");

    let refused = execute(
        &database,
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 32) \
         INSERT INTO blobs (v) SELECT randomblob(16384) FROM c",
    );
    execute(&database, "INSERT INTO blobs (v) VALUES (x'02')").expect("the transaction goes on");
    execute(&database, "COMMIT").expect("the transaction is still open");

    assert!(is_full(&refused), "{refused:?}");
    assert!(!format!("{refused:?}").contains(ROLLED_BACK), "{refused:?}");
    assert_eq!(count(&database, "blobs"), 2);
}

/// FTS5 keeps its index writes in memory until the commit, so the inserts
/// work and the commit is refused. The index keeps neither the text nor
/// the sizes, which it would write at once; such an index takes its rowids
/// from the gadget and is read only through `MATCH`.
#[test]
fn fts5_writes_past_the_bound_fail_at_the_commit_and_are_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(
        &db_path(&dir),
        &[
            SCHEMA,
            "CREATE VIRTUAL TABLE terms USING fts5(body, content='', columnsize=0);",
        ],
        small(BOUND),
    );
    fill(&database, BOUND);
    execute(&database, "BEGIN").expect("begin");

    for rowid in 1..=20 {
        database
            .execute(
                "INSERT INTO terms (rowid, body) \
                 VALUES (?, 'marker ' || replace(hex(randomblob(300)), 'A', ' '))"
                    .to_owned(),
                vec![SqlValue::Integer(rowid)],
                roomy(),
            )
            .expect("an FTS5 insert waits for the commit");
    }
    let commit = execute(&database, "COMMIT");

    assert!(is_full(&commit), "{commit:?}");
    let found = database
        .query(
            "SELECT count(*) FROM terms WHERE terms MATCH 'marker'".to_owned(),
            vec![],
            roomy(),
        )
        .expect("search the index");
    assert_eq!(found, [[SqlValue::Integer(0)]]);
}

// =========================================================
// Migrations
// =========================================================

#[test]
fn a_migration_past_the_room_it_gets_fails_the_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let limits = DatabaseLimits {
        migration_headroom: BOUND,
        ..small(BOUND)
    };

    let opened = GuestDatabase::open(
        &db_path(&dir),
        vec![
            "CREATE TABLE seed (v BLOB);
             WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 64)
             INSERT INTO seed SELECT randomblob(16384) FROM c;"
                .to_owned(),
        ],
        roomy(),
        Arc::default(),
        limits,
    );

    assert!(is_full(&opened), "{:?}", opened.map(|_| ()));
}

/// An update that adds a table to a gadget whose database is full still
/// starts: its migration gets room past the bound.
#[test]
fn a_full_database_still_takes_a_new_migration() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let limits = DatabaseLimits {
        migration_headroom: BOUND,
        ..small(BOUND)
    };
    fill(&open_with(&db_path(&dir), &[SCHEMA], limits), BOUND);

    let updated = open_with(
        &db_path(&dir),
        &[
            SCHEMA,
            "CREATE TABLE tags (name TEXT); CREATE INDEX tags_name ON tags (name);",
        ],
        limits,
    );

    assert_eq!(count(&updated, "tags"), 0);
    let grown = execute(&updated, "INSERT INTO blobs (v) VALUES (randomblob(16384))");
    assert!(
        is_full(&grown),
        "the gadget kept the migration's room: {grown:?}"
    );
}

/// A database larger than the bound and its room, or one whose earlier
/// updates used that room up, still gets room past its own size.
#[test]
fn an_oversized_database_still_takes_a_new_migration() {
    let dir = tempfile::tempdir().expect("create temp dir");
    raw_connection(&db_path(&dir))
        .execute_batch(
            "CREATE TABLE blobs (id INTEGER PRIMARY KEY, v BLOB NOT NULL);
             WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 48)
             INSERT INTO blobs (v) SELECT randomblob(16384) FROM c;
             PRAGMA user_version = 1;",
        )
        .expect("write three times the bound without a bound, its one migration run");
    let limits = DatabaseLimits {
        migration_headroom: BOUND,
        ..small(BOUND)
    };

    let updated = open_with(
        &db_path(&dir),
        &[
            "CREATE TABLE blobs (id INTEGER PRIMARY KEY, v BLOB NOT NULL);",
            "CREATE TABLE tags (name TEXT);",
        ],
        limits,
    );

    assert_eq!(count(&updated, "tags"), 0);
    let grown = execute(&updated, "INSERT INTO blobs (v) VALUES (randomblob(16384))");
    assert!(
        is_full(&grown),
        "the gadget kept the migration's room: {grown:?}"
    );
}

/// The room of the migrations is for the database file; the temporary
/// tables keep their bound while the migrations run.
#[test]
fn a_migration_gets_no_room_past_the_bound_of_the_temporary_tables() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let limits = DatabaseLimits {
        migration_headroom: BOUND,
        ..small(BOUND)
    };

    let opened = GuestDatabase::open(
        &db_path(&dir),
        vec![
            "CREATE TEMP TABLE scratch (v BLOB);
             WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 24)
             INSERT INTO scratch SELECT randomblob(16384) FROM c;"
                .to_owned(),
        ],
        roomy(),
        Arc::default(),
        limits,
    );

    assert!(is_full(&opened), "{:?}", opened.map(|_| ()));
}

// =========================================================
// The WAL
// =========================================================

/// SQLite cuts the WAL back at the first commit after a checkpoint let it
/// start over. The transaction stays below the 1000 pages after which
/// SQLite checkpoints on its own.
#[test]
fn the_first_commit_after_a_checkpoint_cuts_the_wal_back_to_its_limit() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let limits = DatabaseLimits {
        wal_limit: 64 * 1024,
        ..small(MIB)
    };
    let database = open_with(&db_path(&dir), &[SCHEMA], limits);
    execute(
        &database,
        "INSERT INTO blobs (v) VALUES (randomblob(300000))",
    )
    .expect("write 300 kB in one transaction");
    let wal = dir.path().join("storage.sqlite3-wal");
    let grown = std::fs::metadata(&wal).expect("the WAL exists").len();

    raw_connection(&db_path(&dir))
        .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()))
        .expect("checkpoint while the gadget is idle");
    execute(&database, "INSERT INTO blobs (v) VALUES (x'01')").expect("a small commit");

    let after = std::fs::metadata(&wal).expect("the WAL exists").len();
    assert!(grown > 300_000, "the WAL took {grown} bytes");
    assert!(after <= 64 * 1024, "the WAL kept {after} bytes");
}

// =========================================================
// Measured once: the statements whose time grows with the database
// =========================================================

/// Fills a gadget database to the real bound and runs the statements whose
/// time grows with its size. Run alone and by hand:
/// `cargo test -p torchsnap-storage --lib -- --ignored size::tests::measure`;
/// it writes its report to `sqlsize-bench.txt` in the system's temporary
/// directory, since sources do not print to a terminal.
#[test]
#[ignore = "fills 256 MiB; a measurement, not a check"]
fn measure_the_statements_at_the_gadget_bound() {
    use std::fmt::Write as _;
    let mut report = String::new();
    let dir = tempfile::tempdir().expect("create temp dir");
    let wal = dir.path().join("storage.sqlite3-wal");
    let wal_size = || std::fs::metadata(&wal).map(|meta| meta.len()).unwrap_or(0);

    let started = Instant::now();
    let database = open_with(&db_path(&dir), &[SCHEMA], DatabaseLimits::GADGET);
    writeln!(report, "open: {:?}", started.elapsed()).expect("a String takes the text");
    let other = raw_connection(&dir.path().join("other.sqlite3"));
    let started = Instant::now();
    other
        .query_row("PRAGMA temp.page_size", [], |_| Ok(()))
        .expect("open the temporary schema");
    writeln!(
        report,
        "opening a temporary schema: {:?}",
        started.elapsed()
    )
    .expect("a String takes the text");

    let started = Instant::now();
    let batch = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 1000) \
                 INSERT INTO notes (body) SELECT replace(hex(randomblob(600)), 'A', ' ') FROM c";
    let blobs = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 1000) \
                 INSERT INTO blobs (v) SELECT randomblob(1000) FROM c";
    let mut batches = 0;
    let stopped = loop {
        let notes = execute(&database, batch);
        if notes.is_err() {
            break notes;
        }
        let plain = execute(&database, blobs);
        if plain.is_err() {
            break plain;
        }
        batches += 1;
    };
    let file = std::fs::metadata(db_path(&dir)).expect("the file").len();
    writeln!(
        report,
        "fill: {batches} batches in {:?}, stopped: {stopped:?}, file {file} bytes, WAL {} bytes, \
         memory {} bytes",
        started.elapsed(),
        wal_size(),
        database.memory_used()
    )
    .expect("a String takes the text");

    for (label, sql) in [
        ("count(*) of the plain table", "SELECT count(*) FROM blobs"),
        ("count(*) of the FTS5 table", "SELECT count(*) FROM notes"),
        (
            "'integrity-check'",
            "INSERT INTO notes (notes) VALUES ('integrity-check')",
        ),
        (
            "'optimize'",
            "INSERT INTO notes (notes) VALUES ('optimize')",
        ),
        ("'rebuild'", "INSERT INTO notes (notes) VALUES ('rebuild')"),
        (
            "delete 10% of the FTS5 rows",
            "DELETE FROM notes WHERE rowid % 10 = 0",
        ),
        ("DROP TABLE of the plain table", "DROP TABLE blobs"),
        (
            "'rebuild' after the drop",
            "INSERT INTO notes (notes) VALUES ('rebuild')",
        ),
        ("DROP TABLE of the FTS5 table", "DROP TABLE notes"),
    ] {
        let started = Instant::now();
        let result = if sql.starts_with("SELECT") {
            database.query(sql.to_owned(), vec![], roomy()).map(|_| 0)
        } else {
            execute(&database, sql)
        };
        writeln!(
            report,
            "{label}: {:?}, {result:?}, WAL {} bytes, memory {} bytes",
            started.elapsed(),
            wal_size(),
            database.memory_used()
        )
        .expect("a String takes the text");
    }
    let report_path = std::env::temp_dir().join("sqlsize-bench.txt");
    std::fs::write(&report_path, report).expect("write the report");
}

/// Fills gadget databases to the bound, with a plain table of rows of 1000
/// bytes, one of rows of 64 KiB, a table and an index of its text, an FTS5
/// index and an R*Tree index, and times `quick_check` and
/// `integrity_check` over each, over the whole database and over the one
/// table, with time enough and with a deadline of 20 ms. Run alone and by
/// hand:
/// `cargo test -p torchsnap-storage --lib -- --ignored size::tests::measure_the_checks`;
/// it writes its report to `sqlmig-checks.txt` in the system's temporary
/// directory.
#[test]
#[ignore = "fills the gadget bound five times; a measurement, not a check"]
fn measure_the_checks_at_the_gadget_bound() {
    use std::fmt::Write as _;
    let schema = format!(
        "{SCHEMA} CREATE TABLE keyed (id INTEGER PRIMARY KEY, k TEXT NOT NULL); \
         CREATE INDEX keyed_k ON keyed (k); \
         CREATE VIRTUAL TABLE boxes USING rtree(id, x0, x1, y0, y1);"
    );
    let mut report = String::new();
    let fills = [
        (
            "blobs",
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 1000) \
             INSERT INTO blobs (v) SELECT randomblob(1000) FROM c",
        ),
        (
            "blobs",
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 16) \
             INSERT INTO blobs (v) SELECT randomblob(65536) FROM c",
        ),
        (
            "keyed",
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 10000) \
             INSERT INTO keyed (k) SELECT hex(randomblob(32)) FROM c",
        ),
        (
            "notes",
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 1000) \
             INSERT INTO notes (body) SELECT replace(hex(randomblob(600)), 'A', ' ') FROM c",
        ),
        (
            "boxes",
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 10000) \
             INSERT INTO boxes (x0, x1, y0, y1) \
             SELECT x * 7919 % 100000, x * 7919 % 100000 + 1, x * 104729 % 100000, \
             x * 104729 % 100000 + 1 FROM c",
        ),
    ];
    let bounds_of = |limit: Duration| StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    };
    for (table, batch) in fills {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut database = open_with(&db_path(&dir), &[&schema], DatabaseLimits::GADGET);
        let started = Instant::now();
        let mut batches = 0;
        let stopped = loop {
            let filled =
                database.execute(batch.to_owned(), vec![], bounds_of(Duration::from_secs(60)));
            if filled.is_err() {
                break filled;
            }
            batches += 1;
        };
        let file = std::fs::metadata(db_path(&dir)).expect("the file").len();
        writeln!(
            report,
            "{batch}: {batches} batches in {:?}, stopped: {stopped:?}, file {file} bytes",
            started.elapsed()
        )
        .expect("a String takes the text");
        for limit in [Duration::from_secs(600), Duration::from_millis(20)] {
            for sql in [
                "PRAGMA quick_check(1)".to_owned(),
                format!("SELECT * FROM pragma_quick_check('{table}')"),
                "PRAGMA integrity_check(1)".to_owned(),
                format!("SELECT * FROM pragma_integrity_check('{table}')"),
            ] {
                let started = Instant::now();
                let result = database.query(sql.clone(), vec![], bounds_of(limit));
                writeln!(
                    report,
                    "  {sql} ({limit:?}): {:?}, {result:?}",
                    started.elapsed()
                )
                .expect("a String takes the text");
                if matches!(result, Err(GuestSqlError::Abandoned { .. })) {
                    let ended = database.wait_exited(Duration::from_secs(600));
                    writeln!(
                        report,
                        "    the given-up statement ended after {:?}: {ended}",
                        started.elapsed()
                    )
                    .expect("a String takes the text");
                    database = open_with(&db_path(&dir), &[&schema], DatabaseLimits::GADGET);
                }
            }
        }
    }
    let report_path = std::env::temp_dir().join("sqlmig-checks.txt");
    std::fs::write(&report_path, report).expect("write the report");
}

/// Fills a gadget database to the bound with an R*Tree index and times
/// `rtreecheck` over it, with time enough and with a deadline of 20 ms. Run
/// alone and by hand:
/// `cargo test -p torchsnap-storage --lib -- --ignored size::tests::measure_rtreecheck`;
/// it writes its report to `sqlmig-rtreecheck.txt` in the system's
/// temporary directory.
#[test]
#[ignore = "fills the gadget bound; a measurement, not a check"]
fn measure_rtreecheck_at_the_gadget_bound() {
    use std::fmt::Write as _;
    let mut report = String::new();
    let batch = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 10000) \
                 INSERT INTO boxes (x0, x1, y0, y1) \
                 SELECT x * 7919 % 100000, x * 7919 % 100000 + 1, x * 104729 % 100000, \
                 x * 104729 % 100000 + 1 FROM c";
    let bounds_of = |limit: Duration| StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    };
    let dir = tempfile::tempdir().expect("create temp dir");
    let schema = "CREATE VIRTUAL TABLE boxes USING rtree(id, x0, x1, y0, y1);";
    let mut database = open_with(&db_path(&dir), &[schema], DatabaseLimits::GADGET);
    let started = Instant::now();
    let mut batches = 0;
    let stopped = loop {
        let filled = database.execute(batch.to_owned(), vec![], bounds_of(Duration::from_secs(60)));
        if filled.is_err() {
            break filled;
        }
        batches += 1;
    };
    let file = std::fs::metadata(db_path(&dir)).expect("the file").len();
    writeln!(
        report,
        "{batches} batches in {:?}, stopped: {stopped:?}, file {file} bytes",
        started.elapsed()
    )
    .expect("a String takes the text");
    for limit in [Duration::from_secs(600), Duration::from_millis(20)] {
        let started = Instant::now();
        let result = database.query(
            "SELECT rtreecheck('boxes')".to_owned(),
            vec![],
            bounds_of(limit),
        );
        writeln!(
            report,
            "  rtreecheck ({limit:?}): {:?}, {result:?}",
            started.elapsed()
        )
        .expect("a String takes the text");
        if matches!(result, Err(GuestSqlError::Abandoned { .. })) {
            let ended = database.wait_exited(Duration::from_secs(600));
            writeln!(
                report,
                "    the given-up statement ended after {:?}: {ended}",
                started.elapsed()
            )
            .expect("a String takes the text");
            database = open_with(&db_path(&dir), &[schema], DatabaseLimits::GADGET);
        }
    }
    let report_path = std::env::temp_dir().join("sqlmig-rtreecheck.txt");
    std::fs::write(&report_path, report).expect("write the report");
}
