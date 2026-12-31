// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's connection must not reach a denied function through its
//! schema: a column's default, a CHECK constraint or a trigger, also one a
//! database already names when it is opened.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{DatabaseLimits, GuestDatabase, GuestSqlError, StatementBounds};

fn bounds() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    }
}

fn database_path(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("storage.sqlite3")
}

fn open_in(dir: &tempfile::TempDir) -> GuestDatabase {
    GuestDatabase::open(
        &database_path(dir),
        vec!["CREATE TABLE unused (a);".to_owned()],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database")
}

fn execute(database: &GuestDatabase, sql: &str) -> Result<usize, GuestSqlError> {
    database.execute(sql.to_owned(), vec![], bounds())
}

/// Writes `schema` into the gadget's database file as an older host, which
/// allowed every function, could have.
fn written_before(dir: &tempfile::TempDir, schema: &str) {
    crate::raw_connection(&database_path(dir))
        .execute_batch(schema)
        .expect("write the schema");
}

#[track_caller]
fn assert_not_allowed<T: std::fmt::Debug>(result: Result<T, GuestSqlError>, function: &str) {
    match result {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains(&format!("{function}() is not allowed")),
            "{function}: {error:#}"
        ),
        other => panic!("{function} ran: {other:?}"),
    }
}

/// Creates a table whose column `b` defaults to `call`.
fn create_with_default(database: &GuestDatabase, call: &str) -> Result<usize, GuestSqlError> {
    execute(
        database,
        &format!("CREATE TABLE defaults (a, b DEFAULT ({call}))"),
    )
}

/// The refusal of the authorizer, which SQLite asks about the functions of
/// a default when the table is created and when the default is used.
#[track_caller]
fn assert_not_authorized<T: std::fmt::Debug>(result: Result<T, GuestSqlError>, function: &str) {
    match result {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains(&format!("not authorized to use function: {function}")),
            "{function}: {error:#}"
        ),
        other => panic!("{function} ran: {other:?}"),
    }
}

/// Opens a database whose table an older host wrote with a column that
/// defaults to `call`, which the gadget's own SQL may not name.
fn open_with_default_written_before(
    dir: &tempfile::TempDir,
    call: &str,
) -> Result<GuestDatabase, GuestSqlError> {
    written_before(
        dir,
        &format!("CREATE TABLE defaults (a, b DEFAULT ({call}));"),
    );
    GuestDatabase::open(
        &database_path(dir),
        vec!["CREATE TABLE unused (a);".to_owned()],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
}

#[track_caller]
fn assert_schema_names(opened: Result<GuestDatabase, GuestSqlError>, function: &str) {
    match opened {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains(&format!(
                "names SQLite's internal function {function} in its schema"
            )),
            "{function}: {error:#}"
        ),
        Err(other) => panic!("{function}: {other:?}"),
        Ok(_) => panic!("{function}: the database opened"),
    }
}

// =========================================================
// Defaults, constraints and triggers
// =========================================================

#[test]
fn a_default_cannot_name_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let created = create_with_default(&database, "sqlite_compileoption_get(0)");

    assert_not_authorized(created, "sqlite_compileoption_get");
}

#[test]
fn a_default_written_before_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(
        &dir,
        "CREATE TABLE old (a, b DEFAULT (sqlite_compileoption_get(0)));",
    );
    let database = open_in(&dir);

    let inserted = execute(&database, "INSERT INTO old (a) VALUES (1)");

    assert_not_authorized(inserted, "sqlite_compileoption_get");
}

/// The VACUUM runs the schema's `CREATE` statements again, so SQLite asks
/// the authorizer about such a default once more. The database keeps
/// working.
#[test]
fn a_database_with_such_a_default_written_before_is_not_vacuumed() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(
        &dir,
        "CREATE TABLE old (a, b DEFAULT (sqlite_compileoption_get(0)));",
    );
    let database = open_in(&dir);

    let vacuumed = database.vacuum(bounds());

    assert_not_authorized(vacuumed, "sqlite_compileoption_get");
    execute(&database, "INSERT INTO old (a, b) VALUES (1, 2)").expect("the database goes on");
}

#[test]
fn a_check_written_before_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(
        &dir,
        "CREATE TABLE checked (a CHECK (sqlite_compileoption_get(a) IS NOT NULL OR a IS NOT NULL));",
    );
    let database = open_in(&dir);

    let inserted = execute(&database, "INSERT INTO checked (a) VALUES ('00')");

    assert_not_allowed(inserted, "sqlite_compileoption_get");
}

/// SQLite asks the authorizer about a trigger's body each time a statement
/// fires it, so the allowlist refuses it before the replacement could.
#[test]
fn a_trigger_written_before_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(
        &dir,
        "CREATE TABLE fired (a);
         CREATE TRIGGER fires AFTER INSERT ON fired BEGIN SELECT sqlite_compileoption_get(0); END;",
    );
    let database = open_in(&dir);

    let inserted = execute(&database, "INSERT INTO fired (a) VALUES (1)");

    match inserted {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}")
                .contains("not authorized to use function: sqlite_compileoption_get"),
            "{error:#}"
        ),
        other => panic!("sqlite_compileoption_get ran: {other:?}"),
    }
}

/// `json_patch`, `json_pretty` and `unhex` are allowed, so a default may
/// call them as any statement may.
#[test]
fn a_default_runs_unhex_and_json_patch() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(
        &database,
        "CREATE TABLE defaults (a, b DEFAULT (unhex('0a')), \
         c DEFAULT (json_patch('{\"x\": 1}', '{\"y\": 2}')))",
    )
    .expect("create");

    execute(&database, "INSERT INTO defaults (a) VALUES (1)").expect("the defaults run");

    assert_eq!(
        database
            .query("SELECT b, c FROM defaults".to_owned(), vec![], bounds())
            .expect("read"),
        [[
            crate::SqlValue::Blob(vec![0x0a]),
            crate::SqlValue::Text("{\"x\":1,\"y\":2}".into())
        ]]
    );
}

/// The functions the allowlists do not name, as a plain connection lists
/// them, each called at every number of arguments it is listed with. The
/// host's authorizer stands in for the gadget's, which would refuse the
/// call before it reached the replacement.
#[test]
fn every_listed_function_the_allowlist_omits_is_replaced() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let plain = crate::raw_connection(&dir.path().join("plain.sqlite3"));
    let mut statement = plain
        .prepare("SELECT DISTINCT name, narg FROM pragma_function_list ORDER BY name, narg")
        .expect("prepare");
    let listed: Vec<(String, i32)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");
    let denied: Vec<&(String, i32)> = listed
        .iter()
        .filter(|(name, _)| !torchsnap_gadget_sql::policy::function_allowed(name))
        .collect();
    assert!(denied.len() >= 9, "{denied:?}");

    let mut conn =
        crate::sql_storage::open_confined(&database_path(&dir)).expect("open the database");
    torchsnap_gadget_sql::restrict(&mut conn).expect("put the gadget's rules on it");

    for (index, (name, arguments)) in denied.into_iter().enumerate() {
        let call = format!(
            "{name}({})",
            vec!["NULL"; usize::try_from(*arguments).unwrap_or(1)].join(", ")
        );
        let inserted = torchsnap_gadget_sql::size::as_host(&mut conn, |conn| {
            conn.execute_batch(&format!(
                "CREATE TABLE defaults_{index} (a, b DEFAULT ({call}))"
            ))?;
            Ok(conn.execute_batch(&format!("INSERT INTO defaults_{index} (a) VALUES (1)"))?)
        });

        let error = format!("{:#}", inserted.expect_err(name));
        assert!(
            error.contains(&format!("{name}() is not allowed")),
            "{name}: {error}"
        );
    }
}

// =========================================================
// SQLite's internal functions for ALTER TABLE
//
// SQLite refuses these in ordinary SQL only while it resolves an
// expression, and a default is never resolved. `sqlite_drop_column` reads
// the schema at an index it does not check. A gadget's SQL may not name
// them, and a database an older host let a gadget write with one in its
// schema does not open.
// =========================================================

#[test]
fn a_gadget_cannot_write_a_default_that_names_an_alter_function() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let created = execute(
        &open_in(&dir),
        "CREATE TABLE defaults (a, b DEFAULT (sqlite_fail(NULL, NULL)))",
    );

    assert_failed_with(
        created,
        "a gadget's SQL may not name SQLite's internal function sqlite_fail",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_rename_column() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(
            &dir,
            "sqlite_rename_column(NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
        ),
        "sqlite_rename_column",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_rename_table() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(
            &dir,
            "sqlite_rename_table(NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
        ),
        "sqlite_rename_table",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_rename_test() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(
            &dir,
            "sqlite_rename_test(NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
        ),
        "sqlite_rename_test",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_drop_column() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_drop_column(0, 'CREATE TABLE x(p, q)', 1)"),
        "sqlite_drop_column",
    );
}

/// Index 2 is past the two schemas a connection has without an attach, so
/// SQLite's own function would read memory that is not a schema.
#[test]
fn a_default_cannot_make_sqlite_drop_column_read_past_the_schemas() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_drop_column(2, 'CREATE TABLE x(p, q)', 0)"),
        "sqlite_drop_column",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_rename_quotefix() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_rename_quotefix(NULL, NULL)"),
        "sqlite_rename_quotefix",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_drop_constraint() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_drop_constraint(NULL, NULL)"),
        "sqlite_drop_constraint",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_fail() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_fail(NULL, NULL)"),
        "sqlite_fail",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_add_constraint() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_add_constraint(NULL, NULL, NULL)"),
        "sqlite_add_constraint",
    );
}

#[test]
fn a_default_cannot_reach_sqlite_find_constraint() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert_schema_names(
        open_with_default_written_before(&dir, "sqlite_find_constraint(NULL, NULL)"),
        "sqlite_find_constraint",
    );
}

// =========================================================
// SQLite's internal test functions
//
// SQLite computes these while it compiles the statement, and refuses them
// only while it resolves an expression.
// =========================================================

#[test]
fn a_default_cannot_reach_implies_nonnull_row() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let created = create_with_default(&open_in(&dir), "implies_nonnull_row(NULL, NULL)");
    assert_not_authorized(created, "implies_nonnull_row");
}

#[test]
fn a_default_cannot_reach_expr_compare() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let created = create_with_default(&open_in(&dir), "expr_compare(NULL, NULL)");
    assert_not_authorized(created, "expr_compare");
}

#[test]
fn a_default_cannot_reach_expr_implies_expr() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let created = create_with_default(&open_in(&dir), "expr_implies_expr(NULL, NULL)");
    assert_not_authorized(created, "expr_implies_expr");
}

#[test]
fn a_default_cannot_reach_affinity() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let created = create_with_default(&open_in(&dir), "affinity(NULL)");
    assert_not_authorized(created, "affinity");
}

// =========================================================
// ALTER TABLE
//
// SQLite checks the existing rows against a constraint that `ALTER TABLE`
// adds, or against `SET NOT NULL`, in a nested parse that calls its own
// `sqlite_fail` for a row that breaks it.
// =========================================================

fn table_with_rows(database: &GuestDatabase, rows: &[&str]) {
    execute(database, "CREATE TABLE h (a, b)").expect("create");
    for row in rows {
        execute(database, &format!("INSERT INTO h VALUES ({row})")).expect("insert");
    }
}

#[track_caller]
fn assert_failed_with(result: Result<usize, GuestSqlError>, text: &str) {
    match result {
        Err(GuestSqlError::Failed(error)) => {
            assert!(format!("{error:#}").contains(text), "{text}: {error:#}")
        }
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn a_gadget_adds_a_check_to_a_table() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    table_with_rows(&database, &["'short', 1"]);

    execute(&database, "ALTER TABLE h ADD CHECK (length(a) < 10)").expect("the check is added");

    assert_failed_with(
        execute(&database, "INSERT INTO h VALUES ('far too long', 2)"),
        "CHECK constraint failed",
    );
}

#[test]
fn a_check_that_existing_rows_break_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    table_with_rows(&database, &["'far too long', 1"]);

    assert_failed_with(
        execute(&database, "ALTER TABLE h ADD CHECK (length(a) < 10)"),
        "constraint failed",
    );
    execute(&database, "INSERT INTO h VALUES ('also far too long', 2)")
        .expect("the table took no check");
}

/// SQLite looks for a constraint of the same name with its own
/// `sqlite_find_constraint`.
#[test]
fn a_gadget_adds_a_named_constraint_and_a_second_of_that_name_is_refused() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    table_with_rows(&database, &["'short', 1"]);

    execute(
        &database,
        "ALTER TABLE h ADD CONSTRAINT short CHECK (length(a) < 10)",
    )
    .expect("the constraint is added");

    assert_failed_with(
        execute(
            &database,
            "ALTER TABLE h ADD CONSTRAINT short CHECK (b > 0)",
        ),
        "constraint short already exists",
    );
}

#[test]
fn a_gadget_sets_not_null_on_a_column() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    table_with_rows(&database, &["'set', NULL"]);

    execute(&database, "ALTER TABLE h ALTER COLUMN a SET NOT NULL").expect("a holds no NULL");

    assert_failed_with(
        execute(&database, "INSERT INTO h VALUES (NULL, 2)"),
        "NOT NULL constraint failed",
    );
    assert_failed_with(
        execute(&database, "ALTER TABLE h ALTER COLUMN b SET NOT NULL"),
        "constraint failed",
    );
}

/// The allowlist holds for the expression of an added CHECK as for any
/// other.
#[test]
fn a_check_added_by_alter_cannot_call_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    table_with_rows(&database, &["'short', 1"]);

    assert_failed_with(
        execute(
            &database,
            "ALTER TABLE h ADD CHECK (sqlite_compileoption_used('x') = 0)",
        ),
        "not authorized to use function: sqlite_compileoption_used",
    );
}

/// The expression of an added CHECK is resolved first in the gadget's own
/// statement, where the connection's replacement of an internal function
/// passes SQLite's check for internal functions, and then pasted into the
/// nested parse, where SQLite's own internal function runs with the
/// gadget's arguments. So a gadget's SQL may not name one. The arguments
/// here are ones SQLite's functions take without harm.
#[test]
fn alter_cannot_reach_sqlites_internal_functions() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    table_with_rows(&database, &["'short', 1"]);

    for (sql, function) in [
        (
            "ALTER TABLE h ADD CHECK (sqlite_rename_quotefix('main', 'x') IS NOT NULL)",
            "sqlite_rename_quotefix",
        ),
        (
            "ALTER TABLE h ADD CHECK \
             (sqlite_drop_column(0, 'CREATE TABLE x(a, b)', 1) IS NOT NULL)",
            "sqlite_drop_column",
        ),
        (
            "ALTER TABLE h ADD CHECK \
             (\"SQLITE_DROP_COLUMN\"(0, 'CREATE TABLE x(a, b)', 1) IS NOT NULL)",
            "sqlite_drop_column",
        ),
    ] {
        assert_failed_with(
            execute(&database, sql),
            &format!("a gadget's SQL may not name SQLite's internal function {function}"),
        );
    }

    let error = GuestDatabase::open(
        &dir.path().join("migrated.sqlite3"),
        vec![
            "CREATE TABLE h (a); INSERT INTO h VALUES (1);".to_owned(),
            "ALTER TABLE h ADD CHECK (sqlite_rename_quotefix('main', 'x') IS NOT NULL);".to_owned(),
        ],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .map(|_| ())
    .map_err(GuestSqlError::into_anyhow)
    .expect_err("the migration names an internal function");
    assert!(
        format!("{error:#}")
            .contains("migration 2 names SQLite's internal function sqlite_rename_quotefix"),
        "{error:#}"
    );
}

#[test]
fn a_gadget_cannot_call_the_alter_functions_itself() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    for sql in [
        "SELECT sqlite_fail('x', 1)",
        "SELECT sqlite_add_constraint(NULL, NULL, NULL)",
        "SELECT sqlite_find_constraint(NULL, NULL)",
    ] {
        match database.query(sql.to_owned(), vec![], bounds()) {
            Err(GuestSqlError::Failed(error)) => assert!(
                format!("{error:#}").contains("may not name SQLite's internal function"),
                "{sql}: {error:#}"
            ),
            other => panic!("{sql} ran: {other:?}"),
        }
    }
}

unsafe extern "C" fn answers_null(
    ctx: *mut rusqlite::ffi::sqlite3_context,
    _argc: std::ffi::c_int,
    _argv: *mut *mut rusqlite::ffi::sqlite3_value,
) {
    // SAFETY: the context of the running call.
    unsafe { rusqlite::ffi::sqlite3_result_null(ctx) };
}

/// A schema an older host let a gadget write may name one of SQLite's
/// internal `ALTER TABLE` functions in a generated column. The nested
/// parse of `ADD CHECK` or `SET NOT NULL` that reads such a column runs
/// SQLite's own function with the schema's arguments, so the host does not
/// open such a database. The argument 0 here is one `sqlite_drop_column`
/// reads without harm; another would read past the connection's schemas.
#[track_caller]
fn assert_schema_refused(schema: &str, alter: &str) {
    let dir = tempfile::tempdir().expect("create temp dir");
    // An older host's gadget connection replaced the function by one of its
    // own, which SQLite took for an ordinary function in the schema.
    let older = crate::raw_connection(&database_path(&dir));
    // SAFETY: the open connection, no data, a callback that answers NULL.
    let registered = unsafe {
        rusqlite::ffi::sqlite3_create_function_v2(
            older.handle(),
            c"sqlite_drop_column".as_ptr(),
            -1,
            rusqlite::ffi::SQLITE_UTF8 | rusqlite::ffi::SQLITE_DETERMINISTIC,
            std::ptr::null_mut(),
            Some(answers_null),
            None,
            None,
            None,
        )
    };
    assert_eq!(registered, rusqlite::ffi::SQLITE_OK);
    older.execute_batch(schema).expect("write the schema");
    drop(older);

    let opened = GuestDatabase::open(
        &database_path(&dir),
        vec!["CREATE TABLE unused (a);".to_owned()],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    );

    match opened {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains(
                "the gadget's database names SQLite's internal function sqlite_drop_column \
                 in its schema, which a gadget's SQL may not name"
            ),
            "{error:#}"
        ),
        Err(other) => panic!("{other:?}"),
        Ok(database) => {
            let altered = execute(&database, alter);
            panic!("the database opened, and `{alter}` gave {altered:?}")
        }
    }
}

const GENERATED_DROP_COLUMN: &str = "CREATE TABLE h (a, g AS \
     (sqlite_drop_column(0, 'CREATE TABLE x(a, b)', 1))); INSERT INTO h (a) VALUES (1);";

#[test]
fn a_schema_whose_generated_column_reaches_an_alter_function_through_add_check_is_refused() {
    assert_schema_refused(
        GENERATED_DROP_COLUMN,
        "ALTER TABLE h ADD CHECK (g IS NOT NULL)",
    );
}

#[test]
fn a_schema_whose_generated_column_reaches_an_alter_function_through_set_not_null_is_refused() {
    assert_schema_refused(
        GENERATED_DROP_COLUMN,
        "ALTER TABLE h ALTER COLUMN g SET NOT NULL",
    );
}

/// SQLite runs its own `sqlite_drop_constraint` for these in a nested
/// parse, where its built-in functions win over the connection's
/// replacements.
#[test]
fn a_migration_that_drops_constraints_runs() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let database = GuestDatabase::open(
        &database_path(&dir),
        vec![
            "CREATE TABLE kept (a NOT NULL, b, CONSTRAINT positive CHECK (b > 0));".to_owned(),
            "ALTER TABLE kept DROP CONSTRAINT positive; \
             ALTER TABLE kept ALTER COLUMN a DROP NOT NULL;"
                .to_owned(),
        ],
        bounds(),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("the migrations run");

    assert_eq!(
        execute(&database, "INSERT INTO kept (a, b) VALUES (NULL, -1)").expect("insert"),
        1
    );
}
