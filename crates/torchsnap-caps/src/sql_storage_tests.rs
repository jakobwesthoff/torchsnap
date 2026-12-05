// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use tempfile::TempDir;

const LIMIT: Duration = Duration::from_secs(10);

/// One row of a statement without a loop, so SQLite never looks at its
/// progress handler while it runs: 80 calls of about 10 ms each on an
/// M4 Pro and about 20 ms on a four-core x86 machine. A deadline of
/// 100 ms gives it up at about 350 ms, while it still runs, and the tests
/// that wait for its end wait about 1.6 s on the slower machine.
fn loop_free_statement() -> String {
    format!(
        "SELECT {}",
        vec!["length(upper(hex(randomblob(4000000))))"; 80].join(" + ")
    )
}

/// The bounds of a statement that has time enough.
fn roomy() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + LIMIT,
        max_result_bytes: torchsnap_gadget_ui::limits::SQL_RESULT_BYTES,
        abort: None,
    }
}

fn items_cap(dir: &TempDir) -> SqlStorageCap {
    SqlStorageCap::new(
        dir.path().join("sql").join("storage.sqlite3"),
        vec!["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT);".into()],
        LIMIT,
    )
}

// ─── SqlStorageConfig ─────────────────────────────────

#[test]
fn sql_storage_config_stores_migrations() {
    let config = SqlStorageConfig {
        migrations: vec!["CREATE TABLE t (id INTEGER);".into()],
        max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
    };
    assert_eq!(config.migrations.len(), 1);
    assert_eq!(config.migrations[0], "CREATE TABLE t (id INTEGER);");
}

#[test]
fn sql_storage_config_empty_migrations() {
    let config = SqlStorageConfig {
        migrations: vec![],
        max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
    };
    assert!(config.migrations.is_empty());
}

// ─── SqlStorageCap ──────────────────────────────────

#[test]
fn the_cap_creates_nothing_until_it_is_opened() {
    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);

    assert!(!cap.db_path().exists());
    let storage = cap.open().expect("open");

    assert!(cap.db_path().exists());
    let affected = storage
        .execute(
            "INSERT INTO items (id, name) VALUES (?1, ?2)".into(),
            vec![
                torchsnap_storage::SqlValue::Integer(1),
                torchsnap_storage::SqlValue::Text("hello".into()),
            ],
            roomy(),
        )
        .expect("the migration created the table");
    assert_eq!(affected, 1);
}

#[test]
fn the_cap_bounds_the_database_at_the_gadget_size() {
    let tmp = TempDir::new().expect("temp dir");

    let bounds = items_cap(&tmp).open().expect("open").size_bounds();

    let pages = torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES / 4096;
    assert_eq!((bounds.main_pages, bounds.main_page_size), (pages, 4096));
    assert_eq!((bounds.temp_pages, bounds.temp_page_size), (pages, 4096));
}

#[test]
fn a_cap_with_another_bound_bounds_the_database_at_it() {
    let tmp = TempDir::new().expect("temp dir");

    let bounds = items_cap(&tmp)
        .with_database_bound(512 * 1024 * 1024)
        .open()
        .expect("open")
        .size_bounds();

    let pages = 512 * 1024 * 1024 / 4096;
    assert_eq!((bounds.main_pages, bounds.main_page_size), (pages, 4096));
    assert_eq!((bounds.temp_pages, bounds.temp_page_size), (pages, 4096));
}

/// An update lowered the bound below the database's size: the gadget
/// starts and reads its data, a write that needs a new page fails as on
/// a full disk, and its console says why. After the gadget deletes rows
/// and runs VACUUM, the file is back under the bound, which holds.
#[test]
fn a_bound_below_the_databases_size_keeps_the_data_and_says_why_writes_fail() {
    use torchsnap_console::{Collector, Level};
    use torchsnap_host_api::gadget_status::{HostNotes, ProblemNotes};

    const MIB: u64 = 1024 * 1024;
    let fill = |rows: u32| {
        format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) \
                 INSERT INTO items (name) SELECT printf('%.*c', 1024, 'x') FROM n"
        )
    };
    let tmp = TempDir::new().expect("temp dir");
    items_cap(&tmp)
        .open()
        .expect("open with the default bound")
        .execute(fill(2048), vec![], roomy())
        .expect("2 MiB fit 256 MiB");
    let cap = items_cap(&tmp).with_database_bound(MIB);
    let collector = Collector::new(true);
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::new(ProblemNotes::default()),
        collector.log().for_gadget("things"),
    ));

    let database = cap.open().expect("the gadget still starts");

    assert_eq!(
        database
            .query("SELECT count(*) FROM items".into(), vec![], roomy())
            .expect("reads work"),
        [[torchsnap_storage::SqlValue::Integer(2048)]]
    );
    let refused = database
        .execute(fill(1024), vec![], roomy())
        .map_err(torchsnap_storage::GuestSqlError::into_anyhow)
        .expect_err("no new page past the bound");
    assert!(
        format!("{refused:#}").contains("database or disk is full"),
        "{refused:#}"
    );
    let warnings: Vec<String> = collector
        .records()
        .iter()
        .filter(|record| record.level == Level::Warn && record.target == "gadget.cap.sql")
        .map(|record| record.message.to_string())
        .collect();
    let pragma = |name: &str| match database
        .query(format!("PRAGMA {name}"), vec![], roomy())
        .expect("read the pragma")
        .as_slice()
    {
        [row] => match row.as_slice() {
            [torchsnap_storage::SqlValue::Integer(value)] => {
                u64::try_from(*value).expect("positive")
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    let taken = (pragma("page_count") * pragma("page_size")).div_ceil(MIB);
    assert!(taken > 1, "{taken}");
    assert_eq!(
        warnings,
        [format!(
            "The gadget's database takes {taken} MiB, more than the 1 MiB its manifest \
                 allows. It keeps its data, but writes that need more room fail with \
                 \"database or disk is full\" until the gadget deletes rows and runs VACUUM."
        )]
    );

    database
        .execute("DELETE FROM items WHERE id > 10".into(), vec![], roomy())
        .expect("delete");
    database.vacuum(roomy()).expect("the VACUUM runs");
    // About 1.3 MiB: past the bound, within the pages the database had.
    let refused_again = database
        .execute(fill(1000), vec![], roomy())
        .map_err(torchsnap_storage::GuestSqlError::into_anyhow)
        .expect_err("the bound holds after the VACUUM");
    assert!(
        format!("{refused_again:#}").contains("database or disk is full"),
        "{refused_again:#}"
    );
    assert!(
        std::fs::metadata(cap.db_path()).expect("the file").len() <= MIB,
        "the file is under the bound"
    );
}

#[test]
fn a_second_open_keeps_the_data_and_runs_no_migration_again() {
    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    cap.open()
        .expect("first open")
        .execute(
            "INSERT INTO items (id, name) VALUES (1, 'kept')".into(),
            vec![],
            roomy(),
        )
        .expect("insert");

    // A `CREATE TABLE` that ran again would fail this open.
    let rows = cap
        .open()
        .expect("second open")
        .query("SELECT name FROM items".into(), vec![], roomy())
        .expect("query");

    assert_eq!(rows, [[torchsnap_storage::SqlValue::Text("kept".into())]]);
}

/// A gadget turned on again while a statement its last instance gave
/// up still runs would add a second one next to it.
#[test]
fn a_gadget_whose_given_up_statement_still_runs_cannot_open_its_database() {
    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    let database = cap.open().expect("open");
    let loop_free = loop_free_statement();
    database
        .query(
            loop_free,
            vec![],
            StatementBounds {
                deadline: Instant::now() + Duration::from_millis(100),
                ..roomy()
            },
        )
        .expect_err("the statement is given up");

    let refused = cap
        .open()
        .map(|_| ())
        .expect_err("the statement still runs");
    assert_eq!(
        format!("{refused:#}"),
        "the gadget's previous SQL statement is still ending"
    );
    assert!(database.wait_exited(Duration::from_secs(60)));
    cap.open().expect("the statement has ended");
}

/// Writes the schema of a database an older host let a gadget leave
/// behind: one table whose check names SQLite's internal `sqlite_fail`.
fn plant_alter_function_schema(cap: &SqlStorageCap) {
    std::fs::create_dir_all(cap.db_path().parent().expect("a directory")).expect("mkdir");
    let older = torchsnap_storage::raw_connection(cap.db_path());
    older
        .execute_batch(
            "PRAGMA writable_schema = ON;
                 CREATE TABLE h (a);
                 UPDATE sqlite_schema SET sql = 'CREATE TABLE h (a CHECK (sqlite_fail(a, 1)))'
                 WHERE name = 'h';
                 PRAGMA writable_schema = OFF;",
        )
        .expect("plant the schema");
}

/// A gadget without host notes still fails to open the refused
/// database, with the refusal as the error and no record to write.
#[test]
fn a_refused_schema_of_a_cap_without_host_notes_still_fails_the_open() {
    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    plant_alter_function_schema(&cap);

    let refused = cap.open().map(|_| ()).expect_err("the schema is refused");

    assert_eq!(
        format!("{refused:#}"),
        "the gadget's database names SQLite's internal function sqlite_fail in its \
             schema, which a gadget's SQL may not name"
    );
}

/// A database an older host let the gadget write with one of SQLite's
/// internal `ALTER TABLE` functions in its schema does not open, and the
/// gadget's console says why.
#[test]
fn a_schema_that_names_an_alter_function_is_refused_with_a_console_record() {
    use torchsnap_console::{Collector, Level};
    use torchsnap_host_api::gadget_status::{HostNotes, ProblemNotes};

    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    plant_alter_function_schema(&cap);
    let collector = Collector::new(true);
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::new(ProblemNotes::default()),
        collector.log().for_gadget("things"),
    ));

    let refused = cap.open().map(|_| ()).expect_err("the schema is refused");

    let text = "the gadget's database names SQLite's internal function sqlite_fail in its \
                    schema, which a gadget's SQL may not name";
    assert_eq!(format!("{refused:#}"), text);
    let records: Vec<(Level, String)> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.cap.sql")
        .map(|record| (record.level, record.message.to_string()))
        .collect();
    assert_eq!(records, [(Level::Error, text.to_owned())]);
}

/// A database an older host let the gadget write an index on an internal
/// table of a full-text table into does not open: a rebuild of the index
/// would overflow the stack of the thread that runs it and abort the
/// app. The gadget's console says why.
#[test]
fn a_schema_with_an_index_on_a_full_text_tables_internal_table_is_refused_with_a_console_record() {
    use torchsnap_console::{Collector, Level};
    use torchsnap_host_api::gadget_status::{HostNotes, ProblemNotes};

    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    std::fs::create_dir_all(cap.db_path().parent().expect("a directory")).expect("mkdir");
    let older = torchsnap_storage::raw_connection(cap.db_path());
    older
        .execute_batch(
            "CREATE VIRTUAL TABLE notes USING fts5(body);
                 CREATE INDEX burn ON notes_data(length(hex(block)));",
        )
        .expect("plant the schema");
    drop(older);
    let collector = Collector::new(true);
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::new(ProblemNotes::default()),
        collector.log().for_gadget("things"),
    ));

    let refused = cap.open().map(|_| ()).expect_err("the schema is refused");

    let text = "the index burn on notes_data is not allowed: indexes on the internal tables \
                    of the full-text table notes are not allowed";
    assert_eq!(format!("{refused:#}"), text);
    let records: Vec<(Level, String)> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.cap.sql")
        .map(|record| (record.level, record.message.to_string()))
        .collect();
    assert_eq!(records, [(Level::Error, text.to_owned())]);
}

/// A statement the gadget gave up shows on its card while it runs, and
/// its console says when it was given up and when it ended.
#[test]
fn a_given_up_statement_is_a_host_note_until_it_ends() {
    use torchsnap_console::{Collector, Level};
    use torchsnap_host_api::gadget_status::{HostNoteKind, HostNotes, ProblemNotes};

    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    let problems = Arc::new(ProblemNotes::default());
    let collector = Collector::new(true);
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::clone(&problems),
        collector.log().for_gadget("things"),
    ));
    let database = cap.open().expect("open");
    let loop_free = loop_free_statement();

    database
        .query(
            loop_free,
            vec![],
            StatementBounds {
                deadline: Instant::now() + Duration::from_millis(100),
                ..roomy()
            },
        )
        .expect_err("the statement is given up");

    let notes = problems.host_notes();
    let running = &notes["things"];
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].kind, HostNoteKind::SqlWorker);
    assert_eq!(running[0].text, GIVEN_UP_RUNNING);
    assert!(database.wait_exited(Duration::from_secs(60)));
    assert!(problems.host_notes().is_empty());
    let records: Vec<(Level, String)> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.host")
        .map(|record| (record.level, record.message.to_string()))
        .collect();
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[0], (Level::Warn, GIVEN_UP_RUNNING.to_owned()));
    assert_eq!(records[1].0, Level::Info);
    assert!(
        records[1]
            .1
            .starts_with("The SQL statement that ran past its time limit ended after ")
            && records[1]
                .1
                .ends_with(" s. The gadget can be turned on again."),
        "{}",
        records[1].1
    );
}

/// Gives the statement that runs past its deadline up, which leaves the
/// database unusable until the statement ends.
fn give_up_a_statement(database: &GuestDatabase) {
    let loop_free = loop_free_statement();
    database
        .query(
            loop_free,
            vec![],
            StatementBounds {
                deadline: Instant::now() + Duration::from_millis(100),
                ..roomy()
            },
        )
        .expect_err("the statement is given up");
}

/// The host gives each gadget one handle, so a second one is ignored
/// and the notes of the first keep showing the running statement.
#[test]
fn a_second_set_of_host_notes_is_ignored() {
    use torchsnap_console::Collector;
    use torchsnap_host_api::gadget_status::{HostNoteKind, HostNotes, ProblemNotes};

    let tmp = TempDir::new().expect("temp dir");
    let cap = items_cap(&tmp);
    let collector = Collector::new(true);
    let first = Arc::new(ProblemNotes::default());
    let second = Arc::new(ProblemNotes::default());
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::clone(&first),
        collector.log().for_gadget("things"),
    ));
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::clone(&second),
        collector.log().for_gadget("things"),
    ));
    let database = cap.open().expect("open");

    give_up_a_statement(&database);

    let notes = first.host_notes();
    assert_eq!(notes["things"].len(), 1);
    assert_eq!(notes["things"][0].kind, HostNoteKind::SqlWorker);
    assert!(second.host_notes().is_empty());
    assert!(database.wait_exited(Duration::from_secs(60)));
}

/// A database that cannot tell its size says nothing about a bound.
#[test]
fn a_database_that_cannot_tell_its_size_is_not_warned_about() {
    use torchsnap_console::{Collector, Level};
    use torchsnap_host_api::gadget_status::{HostNotes, ProblemNotes};

    let tmp = TempDir::new().expect("temp dir");
    let collector = Collector::new(true);
    let cap = items_cap(&tmp);
    cap.set_host_notes(HostNotes::new(
        "things",
        Arc::new(ProblemNotes::default()),
        collector.log().for_gadget("things"),
    ));
    let database = cap.open().expect("open");
    give_up_a_statement(&database);
    database
        .database_bytes()
        .expect_err("a database with a statement still running is unusable");

    cap.with_database_bound(1)
        .warn_when_past_the_bound(&database);

    assert!(
        collector
            .records()
            .iter()
            .all(|record| record.level != Level::Warn || record.target != "gadget.cap.sql"),
        "{:?}",
        collector.records()
    );
    assert!(database.wait_exited(Duration::from_secs(60)));
}

/// The bound reads in the largest binary unit that divides it.
#[test]
fn a_size_reads_in_the_largest_unit_that_divides_it() {
    const KIB: u64 = 1024;
    assert_eq!(size_text(512 * KIB), "512 KiB");
    assert_eq!(size_text(1500 * KIB), "1500 KiB");
    assert_eq!(size_text(KIB * KIB), "1 MiB");
    assert_eq!(size_text(3 * KIB * KIB), "3 MiB");
    assert_eq!(size_text(2 * KIB * KIB * KIB), "2 GiB");
    assert_eq!(size_text(1024 * KIB * KIB), "1 GiB");
}

/// Only the migration's own progress handler and the wait for it read
/// the flag here; the limit is far away.
#[test]
fn an_abort_ends_the_migrations_long_before_their_limit() {
    let tmp = TempDir::new().expect("temp dir");
    let cap = SqlStorageCap::new(
        tmp.path().join("storage.sqlite3"),
        vec![
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                .into(),
        ],
        LIMIT,
    );
    let started = Instant::now();

    let error = cap
        .open_cut_by(Some(&Arc::new(AtomicBool::new(true))))
        .map(|_| ())
        .expect_err("the migration is cut");

    assert!(
        format!("{error:#}").contains("stopped because the gadget was turned off"),
        "{error:#}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_migration_past_the_limit_fails_the_open() {
    let tmp = TempDir::new().expect("temp dir");
    let cap = SqlStorageCap::new(
        tmp.path().join("storage.sqlite3"),
        vec![
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                .into(),
        ],
        Duration::from_millis(200),
    );

    let error = cap
        .open()
        .map(|_| ())
        .expect_err("the migration never ends");

    assert!(
        format!("{error:#}").contains("ran past the call's time limit"),
        "{error:#}"
    );
}
