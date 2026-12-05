// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! SQLite runs the functions of a column's default, a CHECK constraint and
//! a trigger without asking the authorizer each time, so a gadget's
//! connection must not reach a denied function through them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Denial, Listed, denials};
use crate::storage::{DatabaseLimits, GuestDatabase, GuestSqlError, StatementBounds};

fn bounds() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        max_result_bytes: crate::wasm::runtime::host::sql::MAX_RESULT_BYTES,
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
    crate::storage::raw_connection(&database_path(dir))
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

/// A table whose column `b` defaults to `call`, and an insert that leaves
/// `b` out so SQLite computes the default.
fn insert_with_default(database: &GuestDatabase, call: &str) -> Result<usize, GuestSqlError> {
    execute(
        database,
        &format!("CREATE TABLE defaults (a, b DEFAULT ({call}))"),
    )
    .expect("SQLite accepts any function in a default");
    execute(database, "INSERT INTO defaults (a) VALUES (1)")
}

// =========================================================
// Defaults, constraints and triggers
// =========================================================

#[test]
fn a_default_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let inserted = insert_with_default(&database, "unhex('a', 'b')");

    assert_not_allowed(inserted, "unhex");
}

#[test]
fn a_default_written_before_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(&dir, "CREATE TABLE old (a, b DEFAULT (unhex('a', 'b')));");
    let database = open_in(&dir);

    let inserted = execute(&database, "INSERT INTO old (a) VALUES (1)");

    assert_not_allowed(inserted, "unhex");
}

#[test]
fn a_check_written_before_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(
        &dir,
        "CREATE TABLE checked (a CHECK (unhex(a, 'x') IS NOT NULL OR a IS NOT NULL));",
    );
    let database = open_in(&dir);

    let inserted = execute(&database, "INSERT INTO checked (a) VALUES ('00')");

    assert_not_allowed(inserted, "unhex");
}

/// SQLite asks the authorizer about a trigger's body each time a statement
/// fires it, so the allowlist refuses it before the replacement could.
#[test]
fn a_trigger_written_before_cannot_run_a_denied_function() {
    let dir = tempfile::tempdir().expect("create temp dir");
    written_before(
        &dir,
        "CREATE TABLE fired (a);
         CREATE TRIGGER fires AFTER INSERT ON fired BEGIN SELECT unhex('a', 'b'); END;",
    );
    let database = open_in(&dir);

    let inserted = execute(&database, "INSERT INTO fired (a) VALUES (1)");

    match inserted {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("not authorized to use function: unhex"),
            "{error:#}"
        ),
        other => panic!("unhex ran: {other:?}"),
    }
}

/// The functions the allowlists do not name, as a plain connection lists
/// them, each called at every number of arguments it is listed with.
#[test]
fn every_listed_function_the_allowlist_omits_is_replaced() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let plain = crate::storage::raw_connection(&dir.path().join("plain.sqlite3"));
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
        .filter(|(name, _)| !super::super::policy::function_allowed(name))
        .collect();
    assert!(denied.len() >= 10, "{denied:?}");

    for (index, (name, arguments)) in denied.into_iter().enumerate() {
        let database = open_in(&dir);
        let call = format!(
            "{name}({})",
            vec!["NULL"; usize::try_from(*arguments).unwrap_or(1)].join(", ")
        );
        execute(
            &database,
            &format!("CREATE TABLE defaults_{index} (a, b DEFAULT ({call}))"),
        )
        .expect("SQLite accepts any function in a default");

        let inserted = execute(
            &database,
            &format!("INSERT INTO defaults_{index} (a) VALUES (1)"),
        );

        assert_not_allowed(inserted, name);
    }
}

/// A function a later SQLite adds is denied without being named anywhere.
#[test]
fn a_function_nobody_listed_is_denied_at_every_number_of_arguments() {
    let listed = [
        Listed {
            name: "sqlite_future".to_owned(),
            builtin: true,
            arguments: 2,
            encoding: "utf8".to_owned(),
        },
        Listed {
            name: "sqlite_future".to_owned(),
            builtin: true,
            arguments: 3,
            encoding: "utf8".to_owned(),
        },
        Listed {
            name: "lower".to_owned(),
            builtin: true,
            arguments: 1,
            encoding: "utf8".to_owned(),
        },
    ];

    let denied = denials(&listed);

    let future: Vec<&Denial> = denied
        .iter()
        .filter(|denial| denial.name == "sqlite_future")
        .collect();
    assert_eq!(
        future,
        [&Denial {
            name: "sqlite_future".to_owned(),
            arguments: -1,
            encoding: rusqlite::ffi::SQLITE_UTF8,
        }]
    );
    assert!(
        denied.iter().all(|denial| denial.name != "lower"),
        "{denied:?}"
    );
}

/// An extension's function is replaced at the number of arguments it was
/// registered with: one for any number would lose against it.
#[test]
fn an_extension_s_function_is_denied_at_its_own_number_of_arguments() {
    let listed = [
        Listed {
            name: "rtreecheck".to_owned(),
            builtin: false,
            arguments: -1,
            encoding: "utf8".to_owned(),
        },
        Listed {
            name: "fts3_tokenizer".to_owned(),
            builtin: false,
            arguments: 2,
            encoding: "utf8".to_owned(),
        },
    ];

    let denied = denials(&listed);

    assert!(
        denied.contains(&Denial {
            name: "fts3_tokenizer".to_owned(),
            arguments: 2,
            encoding: rusqlite::ffi::SQLITE_UTF8,
        }),
        "{denied:?}"
    );
    assert!(
        denied.contains(&Denial {
            name: "rtreecheck".to_owned(),
            arguments: -1,
            encoding: rusqlite::ffi::SQLITE_UTF8,
        }),
        "{denied:?}"
    );
}

// =========================================================
// SQLite's internal functions for ALTER TABLE
//
// SQLite refuses these in ordinary SQL only while it resolves an
// expression, and a default is never resolved. `sqlite_drop_column` reads
// the schema at an index it does not check.
// =========================================================

#[test]
fn a_default_cannot_reach_sqlite_rename_column() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(
        &open_in(&dir),
        "sqlite_rename_column(NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
    );
    assert_not_allowed(inserted, "sqlite_rename_column");
}

#[test]
fn a_default_cannot_reach_sqlite_rename_table() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(
        &open_in(&dir),
        "sqlite_rename_table(NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
    );
    assert_not_allowed(inserted, "sqlite_rename_table");
}

#[test]
fn a_default_cannot_reach_sqlite_rename_test() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(
        &open_in(&dir),
        "sqlite_rename_test(NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
    );
    assert_not_allowed(inserted, "sqlite_rename_test");
}

#[test]
fn a_default_cannot_reach_sqlite_drop_column() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(
        &open_in(&dir),
        "sqlite_drop_column(0, 'CREATE TABLE x(p, q)', 1)",
    );
    assert_not_allowed(inserted, "sqlite_drop_column");
}

/// Index 2 is past the two schemas a connection has without an attach, so
/// SQLite's own function would read memory that is not a schema.
#[test]
fn a_default_cannot_make_sqlite_drop_column_read_past_the_schemas() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(
        &open_in(&dir),
        "sqlite_drop_column(2, 'CREATE TABLE x(p, q)', 0)",
    );
    assert_not_allowed(inserted, "sqlite_drop_column");
}

#[test]
fn a_default_cannot_reach_sqlite_rename_quotefix() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "sqlite_rename_quotefix(NULL, NULL)");
    assert_not_allowed(inserted, "sqlite_rename_quotefix");
}

#[test]
fn a_default_cannot_reach_sqlite_drop_constraint() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "sqlite_drop_constraint(NULL, NULL)");
    assert_not_allowed(inserted, "sqlite_drop_constraint");
}

#[test]
fn a_default_cannot_reach_sqlite_fail() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "sqlite_fail(NULL, NULL)");
    assert_not_allowed(inserted, "sqlite_fail");
}

#[test]
fn a_default_cannot_reach_sqlite_add_constraint() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "sqlite_add_constraint(NULL, NULL, NULL)");
    assert_not_allowed(inserted, "sqlite_add_constraint");
}

#[test]
fn a_default_cannot_reach_sqlite_find_constraint() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "sqlite_find_constraint(NULL, NULL)");
    assert_not_allowed(inserted, "sqlite_find_constraint");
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
    let inserted = insert_with_default(&open_in(&dir), "implies_nonnull_row(NULL, NULL)");
    assert_not_allowed(inserted, "implies_nonnull_row");
}

#[test]
fn a_default_cannot_reach_expr_compare() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "expr_compare(NULL, NULL)");
    assert_not_allowed(inserted, "expr_compare");
}

#[test]
fn a_default_cannot_reach_expr_implies_expr() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "expr_implies_expr(NULL, NULL)");
    assert_not_allowed(inserted, "expr_implies_expr");
}

#[test]
fn a_default_cannot_reach_affinity() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let inserted = insert_with_default(&open_in(&dir), "affinity(NULL)");
    assert_not_allowed(inserted, "affinity");
}

// =========================================================
// ALTER TABLE
//
// SQLite checks the existing rows against a constraint that `ALTER TABLE`
// adds in a nested parse, where its own functions win over the
// connection's, so `instr` and the other replaced functions in the check
// would run as SQLite's built-ins, which no deadline stops. A gadget may
// drop constraints but not add them.
// =========================================================

#[track_caller]
fn assert_alter_refused(database: &GuestDatabase, sql: &str) {
    let refused = database.execute(
        sql.to_owned(),
        vec![],
        StatementBounds {
            abort: Some(Arc::new(std::sync::atomic::AtomicBool::new(true))),
            ..bounds()
        },
    );
    match refused {
        Err(GuestSqlError::Failed(error)) => assert!(
            format!("{error:#}").contains("not authorized to use function: sqlite_fail"),
            "{sql}: {error:#}"
        ),
        other => panic!("{sql}: {other:?}"),
    }
}

/// A gadget turned off at once still gets the refusal: SQLite refuses the
/// statement while it prepares it, before any check runs. The values are
/// small, since SQLite's own `instr` over a 16 MB haystack runs for hours.
#[test]
fn a_gadget_cannot_add_a_check_to_a_table() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "CREATE TABLE h (a, b)").expect("create");
    execute(&database, "INSERT INTO h VALUES ('aaaa', 'aab')").expect("insert");

    assert_alter_refused(&database, "ALTER TABLE h ADD CHECK (instr(a, b) >= 0)");
}

#[test]
fn a_gadget_cannot_add_a_named_constraint_to_a_table() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "CREATE TABLE h (a, b)").expect("create");

    assert_alter_refused(
        &database,
        "ALTER TABLE h ADD CONSTRAINT short CHECK (length(a) < 10)",
    );
}

#[test]
fn a_gadget_cannot_set_not_null_on_a_column() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    execute(&database, "CREATE TABLE h (a, b)").expect("create");

    assert_alter_refused(&database, "ALTER TABLE h ALTER COLUMN a SET NOT NULL");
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
