// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, Authorization};
use rusqlite::limits::Limit;

use super::{vacuum, vacuum_with};
use crate::limits::STATEMENT_SIZE_LIMITS;

/// A connection with the confinement and the rules of a gadget's and the
/// size limits of a call's statement, as the host and the SDK's fake open
/// one.
fn gadget_connection() -> Connection {
    let mut conn = Connection::open_in_memory().expect("an in-memory database opens");
    crate::confine::confine_connection(&mut conn).expect("the confinement installs");
    crate::restrict(&mut conn).expect("the gadget's rules install");
    for (limit, value) in STATEMENT_SIZE_LIMITS {
        conn.set_limit(limit, value).expect("set a statement limit");
    }
    conn
}

fn pragma(conn: &Connection, name: &str) -> i64 {
    conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
        .expect("read the pragma")
}

/// A table of 2 000 rows of 1 KiB, of which 1 900 are deleted again.
fn database_with_free_pages(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE notes (body TEXT);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
         INSERT INTO notes SELECT printf('%.*c', 1024, 'x') FROM n;
         DELETE FROM notes WHERE rowid > 100;",
    )
    .expect("fill and empty the table");
}

/// What a gadget may not do, which it still may not after a VACUUM ran
/// or failed: attach a file, attach the empty name, run `VACUUM` itself.
#[track_caller]
fn assert_gadget_rules_hold(conn: &Connection) {
    // SQLite reports the refused attach inside the gadget's own VACUUM as
    // "authorization denied".
    for (sql, text) in [
        (
            "ATTACH '/tmp/a-gadget-reaches-out.sqlite3' AS other",
            "not authorized",
        ),
        ("ATTACH '' AS other", "not authorized"),
        ("VACUUM", "authorization denied"),
    ] {
        let refused = conn.execute_batch(sql).expect_err(sql);
        assert!(refused.to_string().contains(text), "{sql}: {refused}");
    }
    assert_eq!(conn.limit(Limit::SQLITE_LIMIT_ATTACHED).expect("read"), 0);
}

#[test]
fn a_vacuum_drops_the_free_pages() {
    let mut conn = gadget_connection();
    database_with_free_pages(&conn);
    let pages_before = pragma(&conn, "page_count");
    assert!(pragma(&conn, "freelist_count") > 0);

    vacuum(&mut conn).expect("the VACUUM runs");

    assert_eq!(pragma(&conn, "freelist_count"), 0);
    assert!(pragma(&conn, "page_count") < pages_before);
    assert_eq!(
        conn.query_row("SELECT count(*) FROM notes", [], |row| row.get::<_, i64>(0))
            .expect("count"),
        100
    );
}

#[test]
fn a_gadgets_attach_stays_refused_after_a_vacuum() {
    let mut conn = gadget_connection();
    database_with_free_pages(&conn);

    vacuum(&mut conn).expect("the VACUUM runs");

    assert_gadget_rules_hold(&conn);
}

/// SQLite refuses a VACUUM inside a transaction, and the rules come back
/// all the same.
#[test]
fn a_failed_vacuum_restores_the_attach_limit_and_the_authorizer() {
    let mut conn = gadget_connection();
    database_with_free_pages(&conn);
    conn.execute_batch("BEGIN").expect("begin");

    let failed = vacuum(&mut conn).expect_err("a transaction is open");

    assert!(
        format!("{failed:#}").contains("cannot VACUUM from within a transaction"),
        "{failed:#}"
    );
    conn.execute_batch("ROLLBACK").expect("roll back");
    assert_gadget_rules_hold(&conn);
}

/// The schema's `CREATE` statements run again inside the VACUUM, and a
/// migration may have written one longer than a call's statement may be.
#[test]
fn a_vacuum_whose_schema_holds_a_long_create_runs() {
    let mut conn = gadget_connection();
    let columns = (0..80_000)
        .map(|column| format!("column_with_a_long_name_{column:05}"))
        .collect::<Vec<_>>()
        .join(", ");
    let create = format!("CREATE TABLE wide_names (body, \"{columns}\");");
    assert!(create.len() > 2 * 1024 * 1024, "{}", create.len());
    crate::migrate::run(&mut conn, &[("long.sql", &create)], &|| false)
        .expect("the migration runs");
    database_with_free_pages(&conn);

    vacuum(&mut conn).expect("the VACUUM runs");

    assert_eq!(pragma(&conn, "freelist_count"), 0);
}

#[test]
fn the_vacuums_authorizer_allows_only_an_attach_of_the_empty_name() {
    let mut conn = gadget_connection();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let decided = Arc::clone(&seen);
    conn.authorizer(Some(move |ctx: rusqlite::hooks::AuthContext<'_>| {
        let answer = crate::policy::authorize_vacuum(ctx);
        if let AuthAction::Attach { filename } = ctx.action {
            decided
                .lock()
                .expect("not poisoned")
                .push((filename.to_owned(), answer));
        }
        answer
    }))
    .expect("install the authorizer");
    conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 1)
        .expect("allow one attached database");

    for sql in [
        "ATTACH '/tmp/a-gadget-reaches-out.sqlite3' AS other",
        "ATTACH ':memory:' AS other",
        "ATTACH '' AS other",
    ] {
        let _refused_or_attached = conn.execute_batch(sql);
    }

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        [
            (
                "/tmp/a-gadget-reaches-out.sqlite3".to_owned(),
                Authorization::Deny
            ),
            (":memory:".to_owned(), Authorization::Deny),
            (String::new(), Authorization::Allow),
        ]
    );
}

/// What SQLite asks while it runs the VACUUM: its one attach of the empty
/// name, and no detach and no pragma.
#[test]
fn a_vacuum_asks_only_for_its_own_attach() {
    let mut conn = gadget_connection();
    database_with_free_pages(&conn);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let asked = Arc::clone(&seen);

    vacuum_with(&mut conn, move |ctx| {
        match ctx.action {
            AuthAction::Attach { filename } => asked
                .lock()
                .expect("not poisoned")
                .push(format!("attach {filename:?}")),
            AuthAction::Detach { .. } | AuthAction::Pragma { .. } | AuthAction::Unknown { .. } => {
                asked
                    .lock()
                    .expect("not poisoned")
                    .push(format!("{:?}", ctx.action))
            }
            _ => {}
        }
        crate::policy::authorize_vacuum(ctx)
    })
    .expect("the VACUUM runs");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["attach \"\"".to_owned()]
    );
}

/// A schema that an older host let a gadget write with one of SQLite's
/// internal `ALTER TABLE` functions in a generated column: the VACUUM runs
/// the schema's `CREATE` again outside a nested parse, where SQLite refuses
/// an internal function, so it fails and runs nothing. The host does not
/// open such a database at all (`statement::schema_alter_function`); this
/// pins the VACUUM on its own.
#[test]
fn a_vacuum_over_a_schema_that_names_an_alter_function_fails_safely() {
    let mut planted = Connection::open_in_memory().expect("an in-memory database opens");
    planted
        .execute_batch(
            "PRAGMA writable_schema = ON;
             CREATE TABLE h (a, g AS (a + 1));
             INSERT INTO h (a) VALUES (1);
             UPDATE sqlite_schema
             SET sql = 'CREATE TABLE h (a, g AS (sqlite_drop_column(0, ''CREATE TABLE x(a, b)'', 1)))'
             WHERE name = 'h';
             PRAGMA writable_schema = OFF;",
        )
        .expect("plant the schema");
    crate::confine::confine_connection(&mut planted).expect("the confinement installs");
    crate::restrict(&mut planted).expect("the gadget's rules install");

    let failed = vacuum(&mut planted).expect_err("the schema names an internal function");

    assert!(
        format!("{failed:#}").contains("sqlite_drop_column"),
        "{failed:#}"
    );
    assert_gadget_rules_hold(&planted);
}
