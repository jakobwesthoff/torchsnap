// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
    let cases = [
        (wit::SqlError::Full, SqlError::Full),
        (wit::SqlError::TooLarge, SqlError::TooLarge),
        (wit::SqlError::Busy, SqlError::Busy),
        (
            wit::SqlError::Constraint("c".into()),
            SqlError::Constraint("c".into()),
        ),
        (
            wit::SqlError::InvalidStatement("i".into()),
            SqlError::InvalidStatement("i".into()),
        ),
        (
            wit::SqlError::Other("o".into()),
            SqlError::Other("o".into()),
        ),
    ];
    for (host, ours) in cases {
        assert_eq!(SqlError::from(host), ours.clone());
        assert_eq!(SqlError::from(wit::SqlError::from(ours.clone())), ours);
    }
}

#[test]
fn a_value_converts_both_ways() {
    for value in [
        SqlValue::Null,
        SqlValue::Integer(7),
        SqlValue::Real(1.5),
        SqlValue::Text("t".into()),
        SqlValue::Blob(vec![1, 2]),
    ] {
        assert_eq!(SqlValue::from(wit::SqlValue::from(value.clone())), value);
    }
}

#[test]
fn a_constraint_failure_is_a_constraint_error_that_names_it() {
    crate::testing::fakes();
    let db = connection();
    db.execute("CREATE TABLE t (a INTEGER NOT NULL)", &[])
        .expect("creates");

    let error = db
        .execute("INSERT INTO t VALUES (NULL)", &[])
        .expect_err("a NOT NULL column");

    assert!(
        matches!(&error, SqlError::Constraint(text) if text.contains("NOT NULL constraint failed: t.a")),
        "{error:?}"
    );
}

#[test]
fn a_statement_that_does_not_parse_is_an_invalid_statement() {
    crate::testing::fakes();
    let error = connection()
        .query("SELEC 1", &[])
        .expect_err("no such verb");
    assert!(matches!(error, SqlError::InvalidStatement(_)), "{error:?}");
}

#[test]
fn a_statement_over_the_instruction_cap_is_too_large() {
    crate::testing::fakes();
    let db = connection();
    db.execute("CREATE TABLE t (a TEXT)", &[]).expect("creates");
    let rows = vec!["('x')"; 9_000].join(",");

    let error = db
        .execute(&format!("INSERT INTO t VALUES {rows}"), &[])
        .expect_err("more instructions than a statement may have");

    assert_eq!(error, SqlError::TooLarge);
}

#[test]
fn an_injected_busy_reaches_the_gadget_once() {
    let fakes = crate::testing::fakes();
    let db = connection();
    fakes.fail_next_sql(SqlError::Busy);

    assert_eq!(db.query("SELECT 1", &[]), Err(SqlError::Busy));
    assert_eq!(db.query("SELECT 1", &[]).expect("works again").len(), 1);
}

#[test]
fn a_connection_the_host_refuses_comes_back_as_the_error_of_every_call() {
    let fakes = crate::testing::fakes();
    fakes.fail_connection(SqlError::Other("the gadget's database is not open".into()));

    let db = connection();

    let expected = SqlError::Other("the gadget's database is not open".into());
    assert_eq!(db.execute("SELECT 1", &[]), Err(expected.clone()));
    assert_eq!(db.query("SELECT 1", &[]), Err(expected.clone()));
    assert_eq!(db.vacuum(), Err(expected));
}

#[test]
fn the_text_of_a_failure_is_cut_to_four_kib() {
    crate::testing::fakes();
    let statement = format!("SELEC {}", " ".repeat(900 * 1024));

    let error = connection()
        .query(&statement, &[])
        .expect_err("no such verb");

    let SqlError::InvalidStatement(text) = error else {
        panic!("an invalid statement, got {error:?}");
    };
    assert!(text.len() <= 4096, "{} bytes", text.len());
}

#[test]
fn a_connection_that_could_not_open_fails_every_call_with_its_error() {
    let handle = SqlHandle {
        inner: Err(SqlError::Other("the gadget's database is not open".into())),
    };
    let expected = Err(SqlError::Other("the gadget's database is not open".into()));
    assert_eq!(handle.execute("SELECT 1", &[]), expected);
    assert_eq!(
        handle.query("SELECT 1", &[]),
        expected.clone().map(|_: u64| Vec::new())
    );
    assert_eq!(handle.vacuum(), expected.map(|_: u64| ()));
}
