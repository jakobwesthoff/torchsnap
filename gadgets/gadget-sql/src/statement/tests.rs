// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;

use super::prepare_one;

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
        let mut statement = prepare_one(&conn, sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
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

/// A text without a statement prepares as rusqlite prepares an empty text.
#[test]
fn whitespace_and_comments_prepare_to_no_statement() {
    let conn = conn();
    for sql in ["", "   ", "-- nothing\n", ";;;"] {
        let statement = prepare_one(&conn, sql).unwrap_or_else(|e| panic!("{sql:?}: {e}"));
        assert_eq!(statement.column_count(), 0, "{sql:?}");
    }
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
