// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;

use super::{no_statement, prepare_one};

fn conn() -> Connection {
    Connection::open_in_memory().expect("an in-memory database opens")
}

#[test]
fn one_statement_prepares_with_or_without_a_trailing_semicolon_and_comment() {
    let conn = conn();
    for sql in [
        "SELECT 1",
        "SELECT 1;",
        "SELECT 1; -- done\n",
        "  SELECT 1 ;  ;  ",
    ] {
        let mut statement = prepare_one(&conn, sql)
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
            .unwrap_or_else(|| panic!("{sql}: no statement"));
        let one: i64 = statement
            .query_row([], |row| row.get(0))
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
        assert_eq!(one, 1, "{sql}");
    }
}

#[test]
fn a_second_statement_is_refused() {
    let conn = conn();

    let refused = prepare_one(&conn, "SELECT 1; SELECT 2").map(|_| ());

    assert!(
        matches!(refused, Err(rusqlite::Error::MultipleStatement)),
        "{refused:?}"
    );
}

#[test]
fn whitespace_and_comments_prepare_to_no_statement() {
    let conn = conn();
    for sql in ["", "   ", "-- nothing\n", "/* nothing */", ";;;"] {
        let statement = prepare_one(&conn, sql).unwrap_or_else(|e| panic!("{sql:?}: {e}"));
        assert!(statement.is_none(), "{sql:?}");
    }
}

#[test]
fn a_text_without_a_statement_and_without_parameters_is_a_misuse() {
    let failure = no_statement(0);

    assert_eq!(failure.query_step, "read result row");
    assert_eq!(
        failure.error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::ApiMisuse)
    );
    assert_eq!(
        failure.error.to_string(),
        "bad parameter or other API misuse"
    );
}

#[test]
fn a_text_without_a_statement_counts_its_parameters_against_none() {
    let failure = no_statement(2);

    assert_eq!(failure.query_step, "execute SQL query");
    assert_eq!(failure.error, rusqlite::Error::InvalidParameterCount(2, 0));
}

/// 100 000 statements on a thread with 64 KiB of stack: the check of the
/// second statement takes no frame per further statement.
#[test]
fn many_statements_are_refused_on_a_small_stack() {
    let refused = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(|| {
            let conn = conn();
            prepare_one(&conn, &"SELECT(1);".repeat(100_000)).map(|_| ())
        })
        .expect("the thread starts")
        .join()
        .expect("the thread does not panic");

    assert!(
        matches!(refused, Err(rusqlite::Error::MultipleStatement)),
        "{refused:?}"
    );
}

/// SQLite ends a text at a NUL byte, so what follows it would be dropped
/// unseen.
#[test]
fn a_text_with_a_nul_byte_is_refused() {
    let conn = conn();

    let refused = prepare_one(&conn, "SELECT 1\0; SELECT 2").map(|_| ());

    assert!(
        matches!(&refused, Err(rusqlite::Error::NulError(nul)) if nul.nul_position() == 8),
        "{refused:?}"
    );
}

#[track_caller]
fn assert_names_an_internal_function(sql: &str, function: &str) {
    let refused = prepare_one(&conn(), sql).map(|_| ());
    let Err(error) = refused else {
        panic!("{sql}: prepared");
    };
    assert_eq!(
        error.to_string(),
        format!("a gadget's SQL may not name SQLite's internal function {function}"),
        "{sql}"
    );
}

/// SQLite's internal functions for `ALTER TABLE` run with the gadget's
/// arguments when a gadget's `ADD CHECK` names them, so no spelling of the
/// name passes: SQLite reads a function's name without escapes and folds
/// only ASCII case.
#[test]
fn a_statement_that_names_an_alter_function_is_refused() {
    for (sql, function) in [
        ("SELECT sqlite_fail('x', 1)", "sqlite_fail"),
        ("SELECT SQLITE_Fail('x', 1)", "sqlite_fail"),
        ("select SQLITE_DROP_COLUMN(0, 'x', 1)", "sqlite_drop_column"),
        ("SELECT \"sqlite_fail\"('x', 1)", "sqlite_fail"),
        ("SELECT [sqlite_fail]('x', 1)", "sqlite_fail"),
        ("SELECT `sqlite_fail`('x', 1)", "sqlite_fail"),
        ("SELECT 'sqlite_fail'('x', 1)", "sqlite_fail"),
        ("SELECT sqlite_fail ('x', 1)", "sqlite_fail"),
        ("SELECT sqlite_fail\n\t('x', 1)", "sqlite_fail"),
        ("SELECT sqlite_fail/* call */('x', 1)", "sqlite_fail"),
        ("SELECT sqlite_fail-- call\n('x', 1)", "sqlite_fail"),
        (
            "ALTER TABLE h ADD CHECK (\"Sqlite_Rename_QuoteFix\"('main', 'x'))",
            "sqlite_rename_quotefix",
        ),
        (
            "SELECT [sqlite_add_constraint](1, 2, 3)",
            "sqlite_add_constraint",
        ),
        ("SELECT 'sqlite_find_constraint'", "sqlite_find_constraint"),
        (
            "UPDATE t SET a = 1 -- sqlite_rename_table\n",
            "sqlite_rename_table",
        ),
    ] {
        assert_names_an_internal_function(sql, function);
    }
}

/// Only the nine functions of `ALTER TABLE` are refused, and only a name
/// that stands alone: no identifier character of SQLite (ASCII letters and
/// digits, `_`, `$`, any byte past ASCII) next to it, since a function's
/// name could not continue there. SQLite's other functions, and its test
/// functions such as `affinity`, which it computes while it compiles and
/// which read no data, pass.
#[test]
fn a_statement_that_names_other_functions_prepares() {
    let conn = conn();
    for sql in [
        "SELECT sqlite_version()",
        "SELECT 'affinity', 'sqlite_', 'sqlite_drop'",
        "SELECT 1 AS sqlite_failure_count",
        "SELECT 1 AS x_sqlite_fail",
        "SELECT 1 AS \"$sqlite_fail\"",
        "SELECT 1 AS sqlite_fail$",
        "SELECT 1 AS \"übersqlite_fail\"",
    ] {
        prepare_one(&conn, sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
}

/// A schema that an older host let a gadget write names the function in a
/// CHECK; a schema without one names none.
#[test]
fn the_schema_check_finds_an_alter_function_the_schema_names() {
    let conn = conn();
    conn.execute_batch("CREATE TABLE kept (a TEXT CHECK (length(a) < 10));")
        .expect("create");
    assert_eq!(super::schema_alter_function(&conn).expect("read"), None);

    conn.execute_batch(
        "PRAGMA writable_schema = ON;
         CREATE TABLE h (a);
         UPDATE sqlite_schema SET sql = 'CREATE TABLE h (a CHECK (SQLITE_FAIL(a, 1)))'
         WHERE name = 'h';
         PRAGMA writable_schema = OFF;",
    )
    .expect("plant the schema");

    assert_eq!(
        super::schema_alter_function(&conn).expect("read"),
        Some("sqlite_fail")
    );
}
