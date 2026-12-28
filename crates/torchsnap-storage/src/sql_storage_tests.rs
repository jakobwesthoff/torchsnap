// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn open_migrate_insert_query() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let db_path = dir.path().join("test.sqlite3");

    let storage = SqlStorage::open(
        db_path,
        &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
    )
    .expect("open database");

    let affected = storage
        .execute(
            "INSERT INTO items (name) VALUES (?1)",
            &[SqlValue::from("hello")],
        )
        .expect("insert row");
    assert_eq!(affected, 1);

    let names: Vec<String> = storage
        .query_map("SELECT name FROM items", &[], |row| row.get(0))
        .expect("query rows");
    assert_eq!(names, vec!["hello".to_string()]);

    // Querying for a non-existent row should yield an empty result set.
    let missing: Vec<String> = storage
        .query_map(
            "SELECT name FROM items WHERE id = ?1",
            &[SqlValue::from(999i64)],
            |row| row.get(0),
        )
        .expect("query missing row");
    assert!(missing.is_empty());
}

#[test]
fn optional_columns() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let db_path = dir.path().join("test.sqlite3");

    let storage = SqlStorage::open(
        db_path,
        &["CREATE TABLE data (id INTEGER PRIMARY KEY, value TEXT);"],
    )
    .expect("open database");

    storage
        .execute(
            "INSERT INTO data (id, value) VALUES (?1, ?2)",
            &[SqlValue::from(1i64), SqlValue::from("present")],
        )
        .expect("insert with value");

    storage
        .execute(
            "INSERT INTO data (id, value) VALUES (?1, ?2)",
            &[SqlValue::from(2i64), SqlValue::Null],
        )
        .expect("insert with null");

    let results: Vec<(i64, Option<String>)> = storage
        .query_map("SELECT id, value FROM data ORDER BY id", &[], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .expect("query");

    assert_eq!(results, vec![(1, Some("present".to_string())), (2, None),]);
}

#[test]
fn more_placeholders_than_params_is_an_error_not_a_panic() {
    let error = expand_params("SELECT ?, ?", &[SqlValue::List(vec![SqlValue::from(1i64)])])
        .expect_err("one parameter for two placeholders");

    assert_eq!(
        error.to_string(),
        "the SQL has more `?` placeholders than parameters"
    );
}

#[test]
fn a_list_inside_a_list_is_an_error_not_a_panic() {
    let error = expand_params(
        "SELECT ?",
        &[SqlValue::List(vec![SqlValue::List(vec![SqlValue::from(
            1i64,
        )])])],
    )
    .expect_err("nested list");

    assert_eq!(
        error.to_string(),
        "a List parameter cannot hold another List"
    );
}

#[test]
fn a_statement_with_too_few_params_fails_with_the_cause() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage =
        SqlStorage::open(dir.path().join("t.sqlite3"), &["CREATE TABLE t (a);"]).expect("open");

    let error = storage
        .execute(
            "INSERT INTO t VALUES (?), (?)",
            &[SqlValue::List(vec![SqlValue::from(1i64)])],
        )
        .expect_err("too few parameters");

    assert_eq!(
        format!("{error:#}"),
        "expand the SQL parameters: the SQL has more `?` placeholders than parameters"
    );
}

#[test]
fn expand_params_no_lists() {
    let (sql, params) = expand_params(
        "SELECT * FROM t WHERE a = ? AND b = ?",
        &[SqlValue::from(1i64), SqlValue::from("x")],
    )
    .expect("expands");
    assert_eq!(sql, "SELECT * FROM t WHERE a = ? AND b = ?");
    assert_eq!(params.len(), 2);
}

#[test]
fn expand_params_with_list() {
    let (sql, params) = expand_params(
        "SELECT * FROM t WHERE a = ? AND b IN (?)",
        &[
            SqlValue::from("x"),
            SqlValue::List(vec![
                SqlValue::from(1i64),
                SqlValue::from(2i64),
                SqlValue::from(3i64),
            ]),
        ],
    )
    .expect("expands");
    assert_eq!(sql, "SELECT * FROM t WHERE a = ? AND b IN (?, ?, ?)");
    assert_eq!(params.len(), 4);
}

#[test]
fn expand_params_empty_list() {
    let (sql, _params) = expand_params("SELECT * FROM t WHERE a IN (?)", &[SqlValue::List(vec![])])
        .expect("expands");
    assert_eq!(sql, "SELECT * FROM t WHERE a IN (NULL)");
}

#[test]
fn list_query_map() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let db_path = dir.path().join("test.sqlite3");

    let storage = SqlStorage::open(
        db_path,
        &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
    )
    .expect("open database");

    for name in &["alpha", "beta", "gamma", "delta"] {
        storage
            .execute(
                "INSERT INTO items (name) VALUES (?)",
                &[SqlValue::from(*name)],
            )
            .expect("insert");
    }

    let names: Vec<String> = storage
        .query_map(
            "SELECT name FROM items WHERE name IN (?) ORDER BY name",
            &[SqlValue::List(vec![
                SqlValue::from("alpha"),
                SqlValue::from("gamma"),
            ])],
            |row| row.get(0),
        )
        .expect("query with list");

    assert_eq!(names, vec!["alpha", "gamma"]);
}

fn items_storage(dir: &tempfile::TempDir) -> SqlStorage {
    SqlStorage::open(
        dir.path().join("test.sqlite3"),
        &["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);"],
    )
    .expect("open database")
}

fn item_names(storage: &SqlStorage) -> Vec<String> {
    storage
        .query_map("SELECT name FROM items ORDER BY name", &[], |row| {
            row.get(0)
        })
        .expect("query")
}

fn insert(tx: &SqlTransaction<'_>, name: &str) -> Result<usize> {
    tx.execute(
        "INSERT INTO items (name) VALUES (?)",
        &[SqlValue::from(name)],
    )
}

#[test]
fn transaction_commit() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    storage
        .transaction(|tx| {
            insert(tx, "one")?;
            insert(tx, "two")?;
            Ok(())
        })
        .expect("transaction commit");

    assert_eq!(item_names(&storage), vec!["one", "two"]);
}

#[test]
fn transaction_rollback() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    // Insert one row outside the transaction so we can verify
    // it survives the rollback.
    storage
        .execute(
            "INSERT INTO items (name) VALUES (?)",
            &[SqlValue::from("before")],
        )
        .expect("insert before");

    let result: anyhow::Result<()> = storage.transaction(|tx| {
        insert(tx, "inside")?;
        anyhow::bail!("intentional failure");
    });
    assert!(result.is_err());

    // Only the row inserted before the transaction should remain.
    assert_eq!(item_names(&storage), vec!["before"]);
}

#[test]
fn transaction_returns_value() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    let count = storage
        .transaction(|tx| {
            insert(tx, "a")?;
            insert(tx, "b")?;
            let rows: Vec<String> =
                tx.query_map("SELECT name FROM items", &[], |row| row.get(0))?;
            Ok(rows.len())
        })
        .expect("transaction with return value");

    assert_eq!(count, 2);
}

#[test]
fn consecutive_transactions_each_commit() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    for i in 0..5 {
        storage
            .transaction(|tx| insert(tx, &format!("item_{i}")))
            .expect("sequential transaction");
    }

    assert_eq!(
        item_names(&storage),
        vec!["item_0", "item_1", "item_2", "item_3", "item_4"]
    );
}

#[test]
fn a_transaction_holds_the_connection_until_it_ends() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    storage
        .transaction(|_tx| {
            assert!(
                storage.conn.try_lock().is_err(),
                "another thread could run statements inside this transaction"
            );
            Ok(())
        })
        .expect("transaction commits");
}

#[test]
fn a_panic_in_a_transaction_rolls_back_and_leaves_the_storage_usable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        storage.transaction(|tx| -> Result<()> {
            insert(tx, "inside")?;
            panic!("closure fails");
        })
    }));
    assert!(outcome.is_err());

    storage
        .execute(
            "INSERT INTO items (name) VALUES (?)",
            &[SqlValue::from("after")],
        )
        .expect("storage works after the panic");
    assert_eq!(item_names(&storage), vec!["after"]);
}

#[test]
fn statements_from_another_thread_wait_for_the_transaction_and_survive_its_rollback() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = std::sync::Arc::new(items_storage(&dir));
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();

    let other = {
        let storage = std::sync::Arc::clone(&storage);
        std::thread::spawn(move || {
            go_rx.recv().expect("the transaction signals");
            storage
                .execute(
                    "INSERT INTO items (name) VALUES (?)",
                    &[SqlValue::from("other thread")],
                )
                .expect("insert from the other thread");
        })
    };

    let result: Result<()> = storage.transaction(|tx| {
        insert(tx, "transaction")?;
        go_tx.send(()).expect("the other thread listens");
        anyhow::bail!("roll back");
    });
    assert!(result.is_err());
    other.join().expect("the other thread finishes");

    assert_eq!(item_names(&storage), vec!["other thread"]);
}

// =========================================================
// Connection confinement
//
// Every statement below would reach a file other than the
// storage's own database if SQLite ran it.
// =========================================================

/// The full anyhow chain, since the outer context
/// (`execute SQL statement`) hides SQLite's message.
fn error_chain(err: &anyhow::Error) -> String {
    format!("{err:#}")
}

/// A denial reaches the caller as `SQLITE_AUTH`. Its message
/// varies: "not authorized" for a denied statement, the
/// generic "authorization denied" when the denied attach is
/// the one `VACUUM` runs internally.
fn assert_denied_err(err: &anyhow::Error) {
    let code = err
        .chain()
        .find_map(|cause| cause.downcast_ref::<rusqlite::Error>())
        .and_then(rusqlite::Error::sqlite_error_code);
    assert_eq!(
        code,
        Some(rusqlite::ErrorCode::AuthorizationForStatementDenied),
        "unexpected error: {err:#}"
    );
}

fn assert_denied(result: Result<usize>) {
    assert_denied_err(&result.expect_err("SQLite runs the statement"));
}

#[test]
fn attach_of_a_literal_path_is_denied_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other = dir.path().join("other.sqlite3");

    assert_denied(storage.execute(
        &format!("ATTACH DATABASE '{}' AS other", other.display()),
        &[],
    ));
    assert!(!other.exists());
}

#[test]
fn attach_of_a_bound_path_is_denied_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other = dir.path().join("other.sqlite3");

    assert_denied(storage.execute(
        "ATTACH DATABASE ? AS other",
        &[SqlValue::from(other.display().to_string())],
    ));
    assert!(!other.exists());
}

#[test]
fn attach_of_a_computed_path_is_denied_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other = dir.path().join("other.sqlite3");

    assert_denied(storage.execute(
        &format!(
            "ATTACH DATABASE '{}/' || 'other.sqlite3' AS other",
            dir.path().display()
        ),
        &[],
    ));
    assert!(!other.exists());
}

#[test]
fn attach_through_a_query_is_denied_and_leaves_the_other_database_alone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other_dir = tempfile::tempdir().expect("create second temp dir");
    let other = items_storage(&other_dir);
    other
        .execute(
            "INSERT INTO items (name) VALUES (?)",
            &[SqlValue::from("kept")],
        )
        .expect("insert into the other database");
    let other_path = other_dir.path().join("test.sqlite3");

    let err = storage
        .query_map(
            &format!("ATTACH DATABASE '{}' AS other", other_path.display()),
            &[],
            |_| Ok(()),
        )
        .expect_err("SQLite runs the statement");
    assert_denied_err(&err);
    assert_eq!(item_names(&other), vec!["kept"]);
}

#[test]
fn detach_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_denied(storage.execute("DETACH DATABASE other", &[]));
}

#[test]
fn detach_of_a_bound_name_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_denied(storage.execute("DETACH DATABASE ?", &[SqlValue::from("other")]));
}

#[test]
fn vacuum_into_is_denied_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let copy = dir.path().join("copy.sqlite3");

    assert_denied(storage.execute(&format!("VACUUM INTO '{}'", copy.display()), &[]));
    assert!(!copy.exists());
}

#[test]
fn vacuum_into_a_non_utf8_uri_is_denied_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let copy = dir.path().join("copy.sqlite3");

    // The invalid byte sits in a URI query parameter, so the file
    // name itself stays valid UTF-8 and the file system accepts it.
    // rusqlite cannot hand the filename to the authorizer as a
    // `&str` and fails, which SQLite counts as a denial.
    assert_denied(storage.execute(
        &format!(
            "VACUUM INTO 'file:{}?x=' || CAST(X'ff' AS TEXT)",
            copy.display()
        ),
        &[],
    ));
    assert!(!copy.exists());
}

#[test]
fn plain_vacuum_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_denied(storage.execute("VACUUM", &[]));
}

#[test]
fn attach_limit_stops_attach_without_the_authorizer() {
    use rusqlite::hooks::{AuthContext, Authorization};

    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other = dir.path().join("other.sqlite3");

    let mut conn = storage.connection();
    conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
        .expect("remove the authorizer");
    let err = execute_on(
        &conn,
        &format!("ATTACH DATABASE '{}' AS other", other.display()),
        &[],
    )
    .expect_err("SQLite runs the statement");
    assert!(
        error_chain(&err).contains("too many attached databases - max 0"),
        "unexpected error: {err:#}"
    );
    assert!(!other.exists());
}

#[test]
fn a_migration_that_attaches_fails_open_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let other = dir.path().join("other.sqlite3");

    let result = SqlStorage::open(
        dir.path().join("test.sqlite3"),
        &[&format!("ATTACH DATABASE '{}' AS other;", other.display())],
    );
    let err = match result {
        Ok(_) => panic!("the migration ran"),
        Err(err) => err,
    };
    assert_denied_err(&err);
    assert!(!other.exists());
}

#[test]
fn a_denied_statement_inside_a_transaction_leaves_it_usable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other = dir.path().join("other.sqlite3");

    storage
        .transaction(|tx| {
            insert(tx, "before")?;
            assert_denied(tx.execute(
                &format!("ATTACH DATABASE '{}' AS other", other.display()),
                &[],
            ));
            insert(tx, "after")?;
            Ok(())
        })
        .expect("transaction commits");

    assert_eq!(item_names(&storage), vec!["after", "before"]);
}

#[test]
fn a_denied_statement_leaves_the_storage_usable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let other = dir.path().join("other.sqlite3");

    assert_denied(storage.execute(
        &format!("ATTACH DATABASE '{}' AS other", other.display()),
        &[],
    ));
    storage
        .execute(
            "INSERT INTO items (name) VALUES (?)",
            &[SqlValue::from("after")],
        )
        .expect("insert after the denied statement");
    assert_eq!(item_names(&storage), vec!["after"]);
}

#[test]
fn load_extension_is_unavailable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    let result = storage.query_map(
        &format!(
            "SELECT load_extension('{}')",
            dir.path().join("extension").display()
        ),
        &[],
        |_| Ok(()),
    );
    assert!(result.is_err());
}

// =========================================================
// Process-wide pragmas
//
// These pragmas change SQLite state shared by every connection
// in the process. The values are harmless should a test run
// without the confinement: 1 TiB heap limits and the test's
// own temporary directory.
// =========================================================

/// Pragmas that set a value also return rows, so they go
/// through `query_map`.
fn assert_query_denied(storage: &SqlStorage, sql: &str) {
    let err = storage
        .query_map(sql, &[], |_| Ok(()))
        .expect_err("SQLite runs the statement");
    assert_denied_err(&err);
}

const ONE_TIB: u64 = 1 << 40;

#[test]
fn temp_store_directory_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(
        &storage,
        &format!("PRAGMA temp_store_directory = '{}'", dir.path().display()),
    );
}

#[test]
fn data_store_directory_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(
        &storage,
        &format!("PRAGMA data_store_directory = '{}'", dir.path().display()),
    );
}

#[test]
fn soft_heap_limit_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(&storage, &format!("PRAGMA soft_heap_limit = {ONE_TIB}"));
}

#[test]
fn hard_heap_limit_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(&storage, &format!("PRAGMA hard_heap_limit = {ONE_TIB}"));
}

#[test]
fn reading_a_process_wide_pragma_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(&storage, "PRAGMA hard_heap_limit");
}

#[test]
fn reading_a_process_wide_pragma_through_its_table_function_is_denied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(&storage, "SELECT * FROM pragma_hard_heap_limit");
}

#[test]
fn pragma_names_match_case_insensitively() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    assert_query_denied(
        &storage,
        &format!("PRAGMA TEMP_STORE_DIRECTORY = '{}'", dir.path().display()),
    );
}

#[test]
fn other_pragmas_still_work() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    storage
        .execute("PRAGMA user_version = 7", &[])
        .expect("set user_version");
    let version: Vec<i64> = storage
        .query_map("PRAGMA user_version", &[], |row| row.get(0))
        .expect("read user_version");
    assert_eq!(version, vec![7]);

    let mode: Vec<String> = storage
        .query_map("PRAGMA journal_mode", &[], |row| row.get(0))
        .expect("read journal_mode");
    assert_eq!(mode, vec!["wal"]);
}

// =========================================================
// Defensive mode
//
// SQLite's own code parses the database inside the host
// process, so gadget SQL must not hand-write the structures
// it parses.
// =========================================================

#[test]
fn writable_schema_edits_are_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    storage
        .execute("PRAGMA writable_schema = ON", &[])
        .expect("the pragma itself is accepted");
    let err = storage
        .execute(
            "UPDATE sqlite_schema SET sql = sql WHERE name = 'items'",
            &[],
        )
        .expect_err("SQLite edits the schema table");
    assert!(
        error_chain(&err).contains("may not be modified"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn fts_shadow_tables_cannot_be_written() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = SqlStorage::open(
        dir.path().join("test.sqlite3"),
        &["CREATE VIRTUAL TABLE notes USING fts4(body);"],
    )
    .expect("open database");
    storage
        .execute(
            "INSERT INTO notes (body) VALUES (?)",
            &[SqlValue::from("hello")],
        )
        .expect("writing the index itself works");

    let err = storage
        .execute(
            "INSERT INTO notes_segdir VALUES (9, 9, 0, 0, 0, X'00')",
            &[],
        )
        .expect_err("SQLite writes the shadow table");
    assert!(
        error_chain(&err).contains("may not be modified"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn journal_mode_off_is_ignored() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);

    let mode: Vec<String> = storage
        .query_map("PRAGMA journal_mode = OFF", &[], |row| row.get(0))
        .expect("set journal_mode");
    assert_eq!(mode, vec!["wal"]);
}

// =========================================================
// Rows under a result cap
// =========================================================

fn bounds_in(ms: u64, max_result_bytes: usize) -> StatementBounds {
    StatementBounds {
        deadline: std::time::Instant::now() + std::time::Duration::from_millis(ms),
        max_result_bytes,
        abort: None,
    }
}

/// A row is refused before its columns are copied, however many
/// columns share it: the value limit alone would let 100 columns of
/// 1 MB each through.
#[test]
fn a_wide_row_is_refused_before_it_is_copied() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let columns = vec!["randomblob(1000000)"; 100].join(", ");
    let conn = storage.connection();

    let materialized = conn
        .query_row(&format!("SELECT {columns}"), [], |row| {
            Ok(materialize_row(
                row,
                Some(ResultRoom {
                    cap: 16 * 1024 * 1024,
                    left: 16 * 1024 * 1024,
                }),
            )
            .map(|_| ()))
        })
        .expect("the row is produced");

    let error = materialized.expect_err("100 MB in one row is past 16 MiB");
    assert!(
        error.to_string().contains("larger than 16777216 bytes"),
        "{error}"
    );
}

/// The cap is shared by all rows: a row is measured against what the
/// rows before it left, not against the whole cap.
#[test]
fn a_row_is_refused_against_what_the_earlier_rows_left_of_the_cap() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let conn = storage.connection();
    let cap = 16 * 1024 * 1024;

    let materialized = conn
        .query_row("SELECT randomblob(15000000)", [], |row| {
            Ok(materialize_row(
                row,
                Some(ResultRoom {
                    cap,
                    left: 1024 * 1024,
                }),
            )
            .map(|_| ()))
        })
        .expect("the row is produced");

    let error = materialized.expect_err("15 MB do not fit into 1 MiB that is left");
    assert!(
        error.to_string().contains("larger than 16777216 bytes"),
        "{error}"
    );
}

#[test]
fn a_row_within_the_cap_is_materialized() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = items_storage(&dir);
    let conn = storage.connection();

    let row = conn
        .query_row("SELECT 1, 'two', randomblob(10)", [], |row| {
            materialize_row(
                row,
                Some(ResultRoom {
                    cap: 1024,
                    left: 1024,
                }),
            )
        })
        .expect("a small row fits");

    assert_eq!(row.columns.len(), 3);
}

// =========================================================
// Directories, limits and handlers that cannot be set
// =========================================================

#[test]
fn a_database_in_a_directory_that_does_not_exist_yet_creates_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let db_path = dir
        .path()
        .join("gadgets")
        .join("clock")
        .join("storage.sqlite3");

    SqlStorage::open(
        db_path.clone(),
        &["CREATE TABLE items (id INTEGER PRIMARY KEY);"],
    )
    .expect("open database");

    assert!(db_path.is_file());
}

#[test]
fn a_database_below_a_file_fails_to_create_its_directory() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "a file").expect("write the file");

    let error = open_confined(&blocker.join("storage.sqlite3"))
        .expect_err("a file has no directory below it");

    assert!(
        error_chain(&error).starts_with("create database directory"),
        "{error:#}"
    );
}

#[test]
fn a_limit_that_fails_to_set_puts_back_the_ones_set_before_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let conn = open_confined(&dir.path().join("storage.sqlite3")).expect("open");
    let length = conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read");
    let columns = conn.limit(Limit::SQLITE_LIMIT_COLUMN).expect("read");

    let error = set_limits(
        &conn,
        &[
            (Limit::SQLITE_LIMIT_LENGTH, 1000),
            (Limit::SQLITE_LIMIT_COLUMN, 10),
            (Limit::SQLITE_LIMIT_FUNCTION_ARG, -1),
        ],
    )
    .expect_err("a negative limit is refused");

    assert!(
        error_chain(&error).starts_with("set SQLITE_LIMIT_FUNCTION_ARG"),
        "{error:#}"
    );
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read"),
        length
    );
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_COLUMN).expect("read"),
        columns
    );
}

/// The first handler a connection takes is allocated by SQLite, which a
/// gadget at its memory budget is refused.
#[test]
fn a_deadline_that_cannot_be_installed_leaves_the_connection_as_it_was() {
    use crate::guest_sql::alloc;

    let dir = tempfile::tempdir().expect("create temp dir");
    alloc::ensure_installed().expect("the memory bound installs");
    let owner = alloc::Owner::new(8 * 1024 * 1024);
    let _charge = alloc::charge_thread_to(std::sync::Arc::clone(&owner));
    let mut conn = open_confined(&dir.path().join("storage.sqlite3")).expect("open");
    let length = conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read");
    let cut = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let clock = std::sync::Arc::new(ClockSlot::default());
    owner.hold(owner.budget() - owner.used());

    let error = InstalledBounds::install(
        &mut conn,
        &bounds_in(10_000, 4096),
        GuestStatement {
            cut: &cut,
            clock: &clock,
        },
    )
    .err()
    .expect("the handler cannot be installed");

    assert!(
        error_chain(&error).starts_with("install the statement deadline"),
        "{error:#}"
    );
    assert_eq!(
        conn.limit(Limit::SQLITE_LIMIT_LENGTH).expect("read"),
        length
    );
    assert!(clock.current().is_none(), "the clock was cleared again");
}

/// An empty path has no parent to create. SQLite reads it as a private
/// temporary database, which the confinement then applies to like any.
#[test]
fn a_path_without_a_parent_opens_a_private_temporary_database() {
    let conn = open_confined(std::path::Path::new("")).expect("open the temporary database");

    let one: i64 = conn
        .query_row("SELECT 1", [], |row| row.get(0))
        .expect("read from it");

    assert_eq!(one, 1);
}

#[test]
fn binding_a_list_directly_is_an_error_not_a_panic() {
    use rusqlite::types::ToSql;
    let list = SqlValue::List(vec![SqlValue::Integer(1), SqlValue::Integer(2)]);

    let result = list.to_sql();

    assert!(matches!(
        result,
        Err(rusqlite::Error::ToSqlConversionFailure(_))
    ));
}

#[test]
fn a_list_bound_through_rusqlite_fails_the_statement() {
    use rusqlite::types::ToSql;
    let dir = tempfile::tempdir().expect("create temp dir");
    let storage = SqlStorage::open(
        dir.path().join("test.sqlite3"),
        &["CREATE TABLE t (id INTEGER);"],
    )
    .expect("open database");
    let conn = storage.connection();
    let list = SqlValue::List(vec![SqlValue::Integer(1)]);
    let params: [&dyn ToSql; 1] = [&list];

    let result = conn.query_row("SELECT ?1", params.as_slice(), |row| row.get::<_, i64>(0));

    assert!(matches!(
        result,
        Err(rusqlite::Error::ToSqlConversionFailure(_))
    ));
}
