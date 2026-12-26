// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;

use super::{refuse_schema_after, schema_index_on_internal_table};
use crate::statement::prepare_one;

/// A connection with the confinement and the rules of a gadget's, as the
/// host and the SDK's fake open one.
fn gadget_connection() -> Connection {
    let mut conn = Connection::open_in_memory().expect("an in-memory database opens");
    crate::confine::confine_connection(&mut conn).expect("the confinement installs");
    crate::restrict(&mut conn).expect("the gadget's rules install");
    conn
}

/// What a statement's preparation says, as the host's `prepare_one` reads it.
fn prepared(conn: &Connection, sql: &str) -> Result<(), String> {
    prepare_one(conn, sql)
        .map(drop)
        .map_err(|error| error.to_string())
}

const REFUSED: &str = "indexes on the internal tables of the full-text table";

// =========================================================
// A statement that creates the index
// =========================================================

#[test]
fn an_index_on_an_internal_table_of_a_full_text_table_is_refused_as_written_any_way() {
    let fts5 = "CREATE VIRTUAL TABLE notes USING fts5(body)";
    let fts4 = "CREATE VIRTUAL TABLE old USING fts4(body)";
    for (vtab, index, table) in [
        (
            fts5,
            "CREATE INDEX burn ON notes_data(length(hex(block)))",
            "notes_data",
        ),
        (fts5, "CREATE INDEX burn ON notes_data(block)", "notes_data"),
        (fts5, "CREATE INDEX burn ON notes_idx(term)", "notes_idx"),
        (
            fts5,
            "CREATE INDEX burn ON notes_docsize(sz)",
            "notes_docsize",
        ),
        (
            fts5,
            "CREATE INDEX burn ON notes_content(c0)",
            "notes_content",
        ),
        (fts5, "CREATE INDEX burn ON notes_config(k)", "notes_config"),
        (
            fts4,
            "CREATE INDEX burn ON old_content(c0body)",
            "old_content",
        ),
        (
            fts4,
            "CREATE INDEX burn ON old_segments(blockid)",
            "old_segments",
        ),
        (fts4, "CREATE INDEX burn ON old_segdir(level)", "old_segdir"),
        (
            fts4,
            "CREATE INDEX burn ON old_docsize(size)",
            "old_docsize",
        ),
        (fts4, "CREATE INDEX burn ON old_stat(value)", "old_stat"),
        (fts5, "create index burn on notes_data(block)", "notes_data"),
        (fts5, "CREATE INDEX burn ON NOTES_Data(block)", "NOTES_Data"),
        (
            fts5,
            "CREATE UNIQUE INDEX burn ON notes_data(block)",
            "notes_data",
        ),
        (
            fts5,
            "CREATE INDEX IF NOT EXISTS burn ON notes_data(block)",
            "notes_data",
        ),
        (
            fts5,
            "CREATE INDEX \"burn\" ON \"notes_data\"(block)",
            "notes_data",
        ),
        (
            fts5,
            "CREATE INDEX [burn] ON [notes_data](block)",
            "notes_data",
        ),
        (
            fts5,
            "CREATE INDEX `burn` ON `notes_data`(block)",
            "notes_data",
        ),
        (
            fts5,
            "CREATE INDEX main.burn ON notes_data(block)",
            "notes_data",
        ),
        (
            fts5,
            "-- an index\nCREATE /* of mine */ INDEX burn\n ON\tnotes_data ( block )",
            "notes_data",
        ),
        (
            fts5,
            "CREATE INDEX burn ON notes_data(id) WHERE length(hex(block)) > 0",
            "notes_data",
        ),
    ] {
        let conn = gadget_connection();
        conn.execute_batch(vtab)
            .expect("the full-text table is created");

        let refused = prepared(&conn, index).expect_err(index);

        assert!(refused.contains(REFUSED), "{index}: {refused}");
        assert!(refused.contains("burn"), "{index}: {refused}");
        assert!(
            refused.to_lowercase().contains(&table.to_lowercase()),
            "{index}: {refused}"
        );
    }
}

/// SQLite refuses an index in the temp schema on a table of another one.
#[test]
fn a_temporary_index_on_a_table_of_main_is_refused_by_sqlite() {
    let conn = gadget_connection();
    conn.execute_batch("CREATE VIRTUAL TABLE notes USING fts5(body)")
        .expect("the full-text table is created");

    let refused = prepared(&conn, "CREATE INDEX temp.burn ON notes_data(block)")
        .expect_err("a temporary index on a table of main");

    assert!(refused.contains("cannot create a TEMP index"), "{refused}");
}

#[test]
fn an_index_on_a_temporary_full_text_table_is_refused_too() {
    let conn = gadget_connection();
    conn.execute_batch("CREATE VIRTUAL TABLE temp.notes USING fts5(body)")
        .expect("the temporary full-text table is created");

    for index in [
        "CREATE INDEX temp.burn ON notes_data(block)",
        "CREATE INDEX burn ON notes_data(block)",
    ] {
        let refused = prepared(&conn, index).expect_err(index);
        assert!(refused.contains(REFUSED), "{index}: {refused}");
    }
}

#[test]
fn an_index_on_anything_else_is_prepared() {
    let conn = gadget_connection();
    conn.execute_batch(
        "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT);
         CREATE VIRTUAL TABLE notes USING fts5(body);
         CREATE TABLE notes_extra (n);
         CREATE TABLE notes_data_more (n);
         CREATE TABLE foo_data (n);
         CREATE TABLE data (n);
         CREATE TABLE _data (n)",
    )
    .expect("the schema is created");
    for index in [
        "CREATE INDEX a ON docs(length(body))",
        "CREATE INDEX a ON notes_extra(n)",
        "CREATE INDEX a ON notes_data_more(n)",
        "CREATE INDEX a ON foo_data(n)",
        "CREATE INDEX a ON data(n)",
        "CREATE INDEX a ON _data(n)",
        "CREATE TEMP TABLE t (n)",
        "SELECT 'CREATE INDEX a ON notes_data(block)'",
        "CREATE TABLE note_data (n)",
    ] {
        prepared(&conn, index).unwrap_or_else(|error| panic!("{index}: {error}"));
    }
    // SQLite's own refusal of an index on the table itself is not ours.
    let own = prepared(&conn, "CREATE INDEX a ON notes(body)").expect_err("a virtual table");
    assert!(!own.contains(REFUSED), "{own}");
}

#[test]
fn a_refused_statement_leaves_nothing_for_the_next_one() {
    let conn = gadget_connection();
    conn.execute_batch("CREATE VIRTUAL TABLE notes USING fts5(body)")
        .expect("the full-text table is created");
    prepared(&conn, "CREATE INDEX burn ON notes_data(block)").expect_err("refused");

    prepared(&conn, "SELECT 1").expect("the next statement is not refused");
}

// =========================================================
// A migration
// =========================================================

#[test]
fn a_migration_that_indexes_an_internal_table_fails_and_leaves_no_trace() {
    let mut conn = gadget_connection();
    let migrations = [(
        "1",
        "CREATE VIRTUAL TABLE notes USING fts5(body);
         CREATE INDEX burn ON notes_data(length(hex(block)));",
    )];

    let failed = crate::migrate::run(&mut conn, &migrations, &|| false).expect_err("it is refused");

    let text = format!("{failed:#}");
    assert!(text.contains(REFUSED), "{text}");
    assert!(
        text.contains("burn") && text.contains("notes_data"),
        "{text}"
    );
    let tables: i64 = conn
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .expect("read the schema");
    assert_eq!(tables, 0, "the migration is rolled back");
}

#[test]
fn a_migration_that_indexes_what_is_not_internal_runs() {
    let mut conn = gadget_connection();
    let migrations = [(
        "1",
        "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT);
         CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content_rowid='id');
         CREATE INDEX docs_body ON docs(length(body));",
    )];

    crate::migrate::run(&mut conn, &migrations, &|| false).expect("the migration runs");
}

// =========================================================
// A schema that holds the index already
// =========================================================

#[test]
fn a_schema_with_an_index_on_an_internal_table_is_found() {
    let conn = Connection::open_in_memory().expect("open");
    conn.execute_batch(
        "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT);
         CREATE INDEX docs_body ON docs(body);
         CREATE VIRTUAL TABLE notes USING fts5(body);",
    )
    .expect("the schema is created");
    assert_eq!(
        schema_index_on_internal_table(&conn).expect("the schema is read"),
        None
    );

    conn.execute_batch("CREATE INDEX burn ON notes_data(length(hex(block)))")
        .expect("a connection without the gadget's rules creates it");

    let found = schema_index_on_internal_table(&conn)
        .expect("the schema is read")
        .expect("the index is found");
    assert_eq!(found.index, "burn");
    assert_eq!(found.table, "notes_data");
    assert_eq!(found.virtual_table, "notes");
    let text = found.to_string();
    assert!(text.contains(REFUSED) && text.contains("burn"), "{text}");
}

// =========================================================
// The other orders of the same objects
// =========================================================

/// A plain table with the name of an internal table, indexed first, and the
/// full-text table made over it afterwards: SQLite and the modules refuse.
#[test]
fn a_full_text_table_cannot_be_made_over_a_table_with_the_name_of_an_internal_one() {
    for (vtab, suffix) in [
        ("USING fts5(body)", "data"),
        ("USING fts5(body)", "idx"),
        ("USING fts5(body)", "docsize"),
        ("USING fts5(body)", "content"),
        ("USING fts5(body)", "config"),
        ("USING fts4(body)", "content"),
        ("USING fts4(body)", "segments"),
        ("USING fts4(body)", "segdir"),
        ("USING fts4(body)", "docsize"),
    ] {
        let conn = Connection::open_in_memory().expect("open");
        conn.execute_batch(&format!(
            "CREATE TABLE y_{suffix} (a, b);
             CREATE INDEX burn ON y_{suffix}(length(hex(b)))"
        ))
        .expect("a plain table of that name takes the index");

        conn.execute_batch(&format!("CREATE VIRTUAL TABLE y {vtab}"))
            .expect_err(&format!("{vtab} {suffix}"));

        assert_eq!(named(&conn, "y"), 0, "{vtab} {suffix}");
        assert_eq!(
            named(&conn, &format!("y_{suffix}")),
            1,
            "{vtab} {suffix}: the indexed table is still there"
        );
    }
}

/// FTS4 makes `_stat` with `IF NOT EXISTS` and takes the table over, so the
/// host refuses to prepare the full-text table over it.
#[test]
fn a_full_text_table_over_an_indexed_stat_table_is_refused() {
    let conn = Connection::open_in_memory().expect("open");
    conn.execute_batch("CREATE TABLE y_stat (id INTEGER PRIMARY KEY, value BLOB)")
        .expect("a plain table of that name");
    conn.execute_batch("CREATE VIRTUAL TABLE plain_y USING fts4(body)")
        .expect("without an index SQLite takes y_stat over, and so does the host");
    drop(conn);

    for (setup, create, table) in [
        (
            "CREATE TABLE y_stat (id INTEGER PRIMARY KEY, value BLOB);
             CREATE INDEX burn ON y_stat(length(hex(value)))",
            "CREATE VIRTUAL TABLE y USING fts4(body)",
            "y_stat",
        ),
        (
            "CREATE TEMP TABLE y_stat (id INTEGER PRIMARY KEY, value BLOB);
             CREATE INDEX temp.burn ON y_stat(length(hex(value)))",
            "CREATE VIRTUAL TABLE temp.y USING fts4(body)",
            "y_stat",
        ),
    ] {
        let conn = gadget_connection();
        conn.execute_batch(setup)
            .expect("a plain table takes the index");

        let refused = prepared(&conn, create).expect_err(create);

        assert!(refused.contains(REFUSED), "{create}: {refused}");
        assert!(
            refused.contains("burn") && refused.contains(table),
            "{refused}"
        );
    }
}

/// How many objects of the schema have `name`.
fn named(conn: &Connection, name: &str) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name = ?1",
        [name],
        |row| row.get(0),
    )
    .expect("read the schema")
}

#[test]
fn a_full_text_table_cannot_be_renamed_onto_the_names_of_indexed_tables() {
    for suffix in ["data", "idx", "docsize", "content", "config"] {
        let conn = Connection::open_in_memory().expect("open");
        conn.execute_batch(&format!(
            "CREATE VIRTUAL TABLE notes USING fts5(body);
             CREATE TABLE y_{suffix} (a, b);
             CREATE INDEX burn ON y_{suffix}(length(hex(b)))"
        ))
        .expect("the schema is created");

        conn.execute_batch("ALTER TABLE notes RENAME TO y")
            .expect_err(suffix);

        assert_eq!(named(&conn, "notes"), 1, "{suffix}");
        assert_eq!(named(&conn, "y"), 0, "{suffix}");
    }
}

#[test]
fn dropping_and_making_the_tables_again_in_one_batch_finds_the_same_refusals() {
    let conn = Connection::open_in_memory().expect("open");

    let refused = conn
        .execute_batch(
            "CREATE VIRTUAL TABLE y USING fts5(body);
             DROP TABLE y;
             CREATE TABLE y_data (a, b);
             CREATE INDEX burn ON y_data(length(hex(b)));
             CREATE VIRTUAL TABLE y USING fts5(body);",
        )
        .expect_err("the full-text table cannot be made over y_data");

    assert!(refused.to_string().contains("already exists"), "{refused}");
    assert_eq!(named(&conn, "y"), 0);
}

#[test]
fn an_index_on_a_dropped_internal_table_has_no_table_to_stand_on() {
    let conn = Connection::open_in_memory().expect("open");
    conn.execute_batch("CREATE VIRTUAL TABLE y USING fts5(body); DROP TABLE y")
        .expect("the full-text table goes with its tables");

    let refused = conn
        .execute_batch("CREATE INDEX burn ON y_data(block)")
        .expect_err("y_data is gone");

    assert!(refused.to_string().contains("no such table"), "{refused}");
}

// =========================================================
// A statement that makes a table an internal one
// =========================================================

/// Runs `sql` the way the host does, `prepare_one` and a step, and asks
/// what the host asks after it.
fn ran(conn: &Connection, sql: &str) -> Result<(), String> {
    let mut statement = prepare_one(conn, sql)
        .map_err(|error| error.to_string())?
        .expect("the text holds a statement");
    statement
        .raw_query()
        .next()
        .map_err(|error| error.to_string())?;
    match refuse_schema_after(conn).map_err(|error| error.to_string())? {
        Some(index) => Err(index.to_string()),
        None => Ok(()),
    }
}

/// A full-text table's rename gives it the names of the tables a gadget made
/// beforehand, and those become its internal tables with whatever sits on
/// them.
#[test]
fn a_rename_that_makes_an_indexed_table_an_internal_one_is_found_after_it_ran() {
    for (create, table, object, kind) in [
        (
            "CREATE VIRTUAL TABLE bar USING fts3(body)",
            "foo_stat",
            "CREATE INDEX burn ON foo_stat(length(hex(value)))",
            "index burn",
        ),
        (
            "CREATE VIRTUAL TABLE bar USING fts5(body, content='', columnsize=0)",
            "foo_docsize",
            "CREATE INDEX burn ON foo_docsize(length(hex(value)))",
            "index burn",
        ),
        (
            "CREATE VIRTUAL TABLE bar USING fts3(body)",
            "foo_stat",
            "CREATE TRIGGER burn AFTER INSERT ON foo_stat BEGIN SELECT 1; END",
            "trigger burn",
        ),
    ] {
        let conn = gadget_connection();
        conn.execute_batch(&format!(
            "{create}; CREATE TABLE {table} (id INTEGER PRIMARY KEY, value BLOB); {object}"
        ))
        .expect("a plain table takes the object while no full-text table has the name");

        let refused = ran(&conn, "ALTER TABLE bar RENAME TO foo").expect_err(object);

        assert!(refused.contains(REFUSED), "{object}: {refused}");
        assert!(
            refused.contains(&format!("the {kind} on {table}")),
            "{object}: {refused}"
        );
        assert!(refused.contains("table foo "), "{object}: {refused}");
    }
}

/// A virtual table that makes no table of its own, such as `fts5vocab`,
/// still gets the internal-table names of its name: a plain table made
/// before, with a trigger on it, becomes one when the virtual table is made.
#[test]
fn a_virtual_table_that_makes_no_tables_takes_over_a_table_with_a_trigger() {
    let mut conn = Connection::open_in_memory().expect("open");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE ft USING fts5(body);
         CREATE TABLE v_data (id INTEGER PRIMARY KEY, value BLOB);
         CREATE TRIGGER burn AFTER INSERT ON v_data BEGIN SELECT 1; END",
    )
    .expect("a plain table takes the trigger while no virtual table has the name");
    crate::restrict(&mut conn).expect("the gadget's rules install");

    let refused = ran(&conn, "CREATE VIRTUAL TABLE v USING fts5vocab(ft, row)")
        .expect_err("the vocabulary table makes v_data an internal table");

    assert!(refused.contains(REFUSED), "{refused}");
    assert!(refused.contains("the trigger burn on v_data"), "{refused}");
}

#[test]
fn a_statement_that_changes_no_schema_asks_nothing_of_the_schema() {
    let mut conn = Connection::open_in_memory().expect("open");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE notes USING fts5(body);
         CREATE INDEX burn ON notes_data(block);",
    )
    .expect("a connection without the gadget's rules creates it");
    crate::restrict(&mut conn).expect("the gadget's rules install");

    ran(&conn, "SELECT 1").expect("no schema change");
    ran(&conn, "INSERT INTO notes(body) VALUES ('hello')").expect("no schema change");
    let refused = ran(&conn, "CREATE TABLE other (a)").expect_err("a schema change finds it");

    assert!(refused.contains("burn"), "{refused}");
}

#[test]
fn what_is_changed_in_the_schema_of_a_gadget_by_each_kind_of_statement_is_looked_at() {
    for change in [
        "CREATE TABLE other (a)",
        "CREATE TEMP TABLE other (a)",
        "CREATE VIEW other AS SELECT 1",
        "CREATE INDEX other ON docs(a)",
        "CREATE TRIGGER other AFTER INSERT ON docs BEGIN SELECT 1; END",
        "ALTER TABLE docs RENAME TO other",
        "ALTER TABLE docs ADD COLUMN b",
        "DROP INDEX docs_a",
        "DROP TABLE docs",
        "CREATE VIRTUAL TABLE other USING fts5(body)",
    ] {
        let mut conn = Connection::open_in_memory().expect("open");
        conn.execute_batch(
            "CREATE TABLE docs (a, c);
             CREATE INDEX docs_a ON docs(c);
             CREATE VIRTUAL TABLE notes USING fts5(body);
             CREATE INDEX burn ON notes_data(block);",
        )
        .expect("a connection without the gadget's rules creates it");
        crate::restrict(&mut conn).expect("the gadget's rules install");

        let refused = ran(&conn, change).expect_err(change);

        assert!(refused.contains("burn"), "{change}: {refused}");
    }
}

/// The schema a gadget has can hold a temporary trigger on a table of main.
#[test]
fn a_temporary_trigger_on_an_internal_table_of_main_is_found() {
    let conn = Connection::open_in_memory().expect("open");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE notes USING fts5(body);
         CREATE TEMP TRIGGER burn AFTER INSERT ON main.notes_data BEGIN SELECT 1; END",
    )
    .expect("a connection without the gadget's rules creates it");

    let found = schema_index_on_internal_table(&conn)
        .expect("the schema is read")
        .expect("the trigger is found");

    assert_eq!(found.index, "burn");
    assert_eq!(found.table, "notes_data");
    assert!(
        found
            .to_string()
            .starts_with("the trigger burn on notes_data"),
        "{found}"
    );
}

#[test]
fn a_migration_that_makes_a_table_an_internal_one_fails_and_leaves_no_trace() {
    let mut conn = gadget_connection();
    let migrations = [(
        "1",
        "CREATE VIRTUAL TABLE bar USING fts3(body);
         CREATE TABLE foo_stat (id INTEGER PRIMARY KEY, value BLOB);
         CREATE INDEX burn ON foo_stat(length(hex(value)));
         ALTER TABLE bar RENAME TO foo;",
    )];

    let failed = crate::migrate::run(&mut conn, &migrations, &|| false).expect_err("it is refused");

    let text = format!("{failed:#}");
    assert!(
        text.contains(REFUSED) && text.contains("foo_stat"),
        "{text}"
    );
    let objects: i64 = conn
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .expect("read the schema");
    assert_eq!(objects, 0, "the migration is rolled back");
}

// =========================================================
// Why the refusal exists
// =========================================================

/// An FTS5 `'rebuild'` over an expression index on a shadow table recurses
/// without end: a 256 MiB stack overflows as the default one does, with ten
/// documents. The process aborts, so the test is run by hand.
#[test]
#[ignore = "aborts the process with a stack overflow"]
fn a_rebuild_over_an_expression_index_on_a_shadow_table_overflows_the_stack() {
    let conn = Connection::open_in_memory().expect("open");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE f USING fts5(body);
         INSERT INTO f(body) VALUES ('one'), ('two');
         CREATE INDEX burn ON f_data(length(hex(block)))",
    )
    .expect("a connection without the gadget's rules creates it");

    conn.execute_batch("INSERT INTO f(f) VALUES('rebuild')")
        .expect("never reached");
}
