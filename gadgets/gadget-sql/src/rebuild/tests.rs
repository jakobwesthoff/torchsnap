// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::Connection;

use super::{bounded_by_size, fts5_content, fts5_rebuild_target, names_content};

// =========================================================
// The statement
// =========================================================

#[test]
fn the_literal_rebuild_statement_names_its_table() {
    let accepted = [
        ("INSERT INTO notes(notes) VALUES('rebuild')", "notes"),
        ("insert into notes(notes) values('rebuild')", "notes"),
        ("INSERT INTO notes(notes) VALUES('REBUILD')", "notes"),
        ("INSERT INTO notes (notes) VALUES ('rebuild');", "notes"),
        ("INSERT INTO Notes(nOTES) VALUES('rebuild')", "Notes"),
        (
            "INSERT INTO \"my notes\"(\"my notes\") VALUES('rebuild')",
            "my notes",
        ),
        (
            "INSERT INTO \"a\"\"b\"(\"a\"\"b\") VALUES('rebuild')",
            "a\"b",
        ),
        ("INSERT INTO [notes]([notes]) VALUES('rebuild')", "notes"),
        ("INSERT INTO `notes`(`notes`) VALUES('rebuild')", "notes"),
        ("INSERT INTO \"notes\"(notes) VALUES('rebuild')", "notes"),
        (
            "INSERT INTO\n  notes ( notes )\n  VALUES ( 'rebuild' )\n;\n",
            "notes",
        ),
        (
            "-- a note\nINSERT INTO notes(notes) VALUES('rebuild')",
            "notes",
        ),
        (
            "INSERT /* the index */ INTO notes(notes) VALUES('rebuild') -- end",
            "notes",
        ),
        ("INSERT INTO notes(notes)VALUES('rebuild')", "notes"),
        ("INSERT INTO ünï(ünï) VALUES('rebuild')", "ünï"),
        // SQLite ends an unclosed block comment at the end of the text.
        (
            "INSERT INTO notes(notes) VALUES('rebuild') /* open",
            "notes",
        ),
    ];
    for (sql, table) in accepted {
        assert_eq!(fts5_rebuild_target(sql).as_deref(), Some(table), "{sql}");
    }
}

#[test]
fn any_other_text_has_no_rebuild_target() {
    let refused = [
        "",
        "   ",
        "INSERT INTO notes(notes) VALUES('optimize')",
        "INSERT INTO notes(notes) VALUES('integrity-check')",
        "INSERT INTO notes(notes) VALUES('rebuilds')",
        "INSERT INTO notes(notes) VALUES('rebuil')",
        "INSERT INTO notes(notes) VALUES(' rebuild')",
        "INSERT INTO notes(notes) VALUES(\"rebuild\")",
        "INSERT INTO notes(notes) VALUES(?1)",
        "INSERT INTO notes(notes) VALUES(?)",
        "INSERT INTO notes(other) VALUES('rebuild')",
        "INSERT INTO notes(notes, rank) VALUES('rebuild', 1)",
        "INSERT INTO notes(notes) VALUES('rebuild', 1)",
        "INSERT INTO main.notes(notes) VALUES('rebuild')",
        "INSERT OR REPLACE INTO notes(notes) VALUES('rebuild')",
        "REPLACE INTO notes(notes) VALUES('rebuild')",
        "INSERT INTO notes VALUES('rebuild')",
        "INSERT INTO notes(notes) SELECT 'rebuild'",
        "INSERT INTO notes(notes) VALUES('rebuild') RETURNING *",
        "INSERT INTO notes(notes) VALUES('rebuild'); SELECT 1",
        "INSERT INTO notes(notes) VALUES('rebuild');;",
        "INSERT INTO notes(notes) VALUES('rebuild') -- x\nSELECT 1",
        "INSERT INTO notes(notes) VALUES('rebuild'",
        "INSERT INTO notes(notes) VALUES('rebuild\0')",
        "INSERT INTO notes(notes) VALUES('rebuild')\0",
        "INSERT INTO \"notes(notes) VALUES('rebuild')",
        "INSERTINTO notes(notes) VALUES('rebuild')",
        "INSERT INTOnotes(notes) VALUES('rebuild')",
        "INSERT INTO notes(notes) VALUESS('rebuild')",
        "SELECT 'rebuild'",
        "INSERT INTO 'notes'('notes') VALUES('rebuild')",
        "INSERT INTO notes(notes) VALUES('rebuild') x",
    ];
    for sql in refused {
        assert_eq!(fts5_rebuild_target(sql), None, "{sql:?}");
    }
}

// =========================================================
// The table
// =========================================================

/// A connection with the rules of a gadget's, which the host checks a
/// table on.
fn gadget_connection() -> Connection {
    let conn = Connection::open_in_memory().expect("an in-memory database opens");
    crate::confine::confine_connection(&conn).expect("the confinement installs");
    crate::restrict(&conn).expect("the gadget's rules install");
    conn
}

/// Whether the rebuild of `name` stays inside what grows with the
/// database, in a database made by `schema`.
fn bounded(schema: &str, name: &str) -> bool {
    let conn = gadget_connection();
    conn.execute_batch(schema).expect("the schema is valid");
    bounded_by_size(&conn, name).expect("the check runs")
}

#[test]
fn an_fts5_table_with_its_own_content_is_bounded() {
    for (schema, name) in [
        ("CREATE VIRTUAL TABLE notes USING fts5(body)", "notes"),
        ("CREATE VIRTUAL TABLE notes USING FTS5(body)", "notes"),
        ("CREATE VIRTUAL TABLE notes USING fts5 (body)", "notes"),
        (
            "CREATE VIRTUAL TABLE IF NOT EXISTS notes USING fts5(body)",
            "notes",
        ),
        (
            "CREATE VIRTUAL TABLE \"my notes\" USING fts5(body)",
            "my notes",
        ),
        ("CREATE VIRTUAL TABLE [notes] USING fts5(body)", "NOTES"),
        (
            "CREATE VIRTUAL TABLE notes USING fts5(body, tokenize = 'porter')",
            "notes",
        ),
        (
            "CREATE VIRTUAL TABLE notes USING fts5(body, content='')",
            "notes",
        ),
        (
            "CREATE VIRTUAL TABLE notes USING fts5(body, content=\"\")",
            "notes",
        ),
        (
            "CREATE VIRTUAL TABLE notes USING fts5(body, content='', columnsize=0)",
            "notes",
        ),
        (
            "CREATE VIRTUAL TABLE notes USING fts5(content, body)",
            "notes",
        ),
        (
            "CREATE VIRTUAL TABLE notes USING fts5(body, contentless_delete=1, content='')",
            "notes",
        ),
        ("CREATE VIRTUAL TABLE temp.notes USING fts5(body)", "notes"),
    ] {
        assert!(bounded(schema, name), "{schema}");
    }
}

#[test]
fn an_fts5_table_over_a_plain_table_is_bounded() {
    for content in [
        "content='docs'",
        "content = 'docs'",
        "content=\"docs\"",
        "content=[docs]",
        "content=`docs`",
        "content=docs",
        "CONTENT='Docs'",
        "content_rowid='id', content='docs'",
    ] {
        let schema = format!(
            "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT); \
             CREATE VIRTUAL TABLE notes USING fts5(body, {content})"
        );
        assert!(bounded(&schema, "notes"), "{content}");
    }
}

#[test]
fn a_stored_generated_column_of_the_content_is_computed_at_write_and_bounded() {
    let schema = "CREATE TABLE docs (id INTEGER PRIMARY KEY, raw TEXT, \
                  body TEXT GENERATED ALWAYS AS (upper(raw)) STORED); \
                  CREATE VIRTUAL TABLE notes USING fts5(body, content='docs')";
    assert!(bounded(schema, "notes"));
}

#[test]
fn a_name_that_is_not_an_fts5_table_is_not_bounded() {
    for (schema, name) in [
        // A plain table with a column of its own name can have a trigger.
        ("CREATE TABLE notes (notes TEXT)", "notes"),
        (
            "CREATE TABLE notes (notes TEXT); \
             CREATE TRIGGER t AFTER INSERT ON notes BEGIN SELECT 1; END",
            "notes",
        ),
        (
            "CREATE TABLE src (n); CREATE VIEW notes AS SELECT n AS notes FROM src",
            "notes",
        ),
        ("CREATE VIRTUAL TABLE notes USING fts4(body)", "notes"),
        ("CREATE VIRTUAL TABLE notes USING fts3(body)", "notes"),
        (
            "CREATE VIRTUAL TABLE notes USING rtree(id, x0, x1)",
            "notes",
        ),
        ("CREATE VIRTUAL TABLE notes USING fts5(body)", "missing"),
        ("CREATE VIRTUAL TABLE notes USING fts5(body)", ""),
        // The text of the module in a place that is not the module.
        (
            "CREATE TABLE notes (notes TEXT DEFAULT 'USING fts5(')",
            "notes",
        ),
        ("CREATE TABLE notes (notes TEXT) /* USING fts5( */", "notes"),
        (
            "CREATE VIRTUAL TABLE \"x USING fts5(\" USING rtree(id, x0, x1)",
            "x USING fts5(",
        ),
        // Shadow tables of an FTS5 table are plain tables.
        ("CREATE VIRTUAL TABLE notes USING fts5(body)", "notes_data"),
    ] {
        assert!(!bounded(schema, name), "{schema} / {name}");
    }
}

#[test]
fn a_temp_table_that_shadows_the_fts5_table_decides() {
    let schema = "CREATE VIRTUAL TABLE notes USING fts5(body); \
                  CREATE TEMP TABLE notes (notes TEXT)";
    assert!(!bounded(schema, "notes"));
    let schema = "CREATE TABLE notes (notes TEXT); \
                  CREATE VIRTUAL TABLE temp.notes USING fts5(body)";
    assert!(bounded(schema, "notes"));
}

#[test]
fn an_fts5_table_whose_content_runs_other_work_is_not_bounded() {
    for schema in [
        // A view runs any read SQL under the rebuild.
        "CREATE VIEW docs AS WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) \
         SELECT x AS id, x AS body FROM c; \
         CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content_rowid='id')",
        // A virtual table is read through its module.
        "CREATE VIRTUAL TABLE docs USING fts5(body); \
         CREATE VIRTUAL TABLE notes USING fts5(body, content='docs')",
        // A name that is nothing.
        "CREATE VIRTUAL TABLE notes USING fts5(body, content='nothing')",
        // A VIRTUAL generated column is computed on every read.
        "CREATE TABLE docs (id INTEGER PRIMARY KEY, \
         body TEXT GENERATED ALWAYS AS (hex(zeroblob(1000))) VIRTUAL); \
         CREATE VIRTUAL TABLE notes USING fts5(body, content='docs')",
        "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT, \
         other TEXT AS (hex(zeroblob(1000)))); \
         CREATE VIRTUAL TABLE notes USING fts5(body, content='docs')",
        // Two options, which FTS5 refuses to create, and text this reader cannot read.
        "CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content='docs')",
    ] {
        let conn = gadget_connection();
        // SQLite refuses some of these at create time; the check must not
        // grant what it cannot read either way.
        let _created = conn.execute_batch(schema);
        assert!(
            !bounded_by_size(&conn, "notes").expect("the check runs"),
            "{schema}"
        );
    }
}

/// FTS5 takes any prefix of an option's name for the option, so `c='docs'`
/// names the content table as `content='docs'` does.
#[test]
fn a_shortened_content_option_is_the_content_option() {
    for key in [
        "c", "co", "con", "cont", "conte", "conten", "content", "CON", "Conten",
    ] {
        let view_as_content = format!(
            "CREATE VIEW docs AS WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) \
             SELECT x AS id, x AS body FROM c; \
             CREATE VIRTUAL TABLE notes USING fts5(body, {key}='docs', content_rowid='id')"
        );
        let conn = gadget_connection();
        conn.execute_batch(&view_as_content)
            .expect("FTS5 takes the shortened option");
        assert!(
            !bounded_by_size(&conn, "notes").expect("the check runs"),
            "{key}"
        );
        let plain_table = format!(
            "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT); \
             CREATE VIRTUAL TABLE notes USING fts5(body, {key} = 'docs')"
        );
        assert!(bounded(&plain_table, "notes"), "{key}");
    }
}

#[test]
fn an_option_that_only_starts_like_content_is_another_option() {
    for option in [
        "content_rowid='id'",
        "contentless_delete=1",
        "contentless_unindexed=1",
    ] {
        let sql = format!("CREATE VIRTUAL TABLE t USING fts5(a, {option})");
        assert_eq!(fts5_content(&sql), Some(None), "{sql}");
    }
    // `columnsize` and `detail` start with a letter `content` starts with
    // too, but FTS5 reads them whole.
    for option in [
        "columnsize=0",
        "col=0",
        "detail=none",
        "d=none",
        "p='2'",
        "t='porter'",
    ] {
        let sql = format!("CREATE VIRTUAL TABLE t USING fts5(a, {option})");
        assert_eq!(fts5_content(&sql), Some(None), "{sql}");
    }
}

/// A foreign key that names a shadow table of the FTS5 table runs its
/// actions, and the triggers of the child, when the rebuild empties the
/// shadow table.
#[test]
fn a_foreign_key_to_a_shadow_table_makes_the_rebuild_unbounded() {
    for shadow in [
        "data", "idx", "docsize", "content", "config", "DATA", "Docsize",
    ] {
        let schema = format!(
            "CREATE VIRTUAL TABLE notes USING fts5(body); \
             CREATE TABLE child (id REFERENCES notes_{shadow}(id) ON DELETE CASCADE)"
        );
        assert!(!bounded(&schema, "notes"), "{shadow}");
    }
    // The shadow table's name is SQLite's to compare without regard to case.
    let other_case = "CREATE VIRTUAL TABLE notes USING fts5(body); \
                      CREATE TABLE child (id REFERENCES NOTES_Data(id))";
    assert!(!bounded(other_case, "notes"));
    let temp = "CREATE VIRTUAL TABLE temp.notes USING fts5(body); \
                CREATE TEMP TABLE child (id REFERENCES notes_data(id) ON DELETE CASCADE)";
    assert!(!bounded(temp, "notes"));
}

/// An index or a trigger on a shadow table runs with every row the rebuild
/// writes into it.
#[test]
fn an_index_or_a_trigger_on_a_shadow_table_makes_the_rebuild_unbounded() {
    for (object, kind) in [
        (
            "CREATE INDEX burn ON notes_data(length(hex(zeroblob(10))))",
            "expression index",
        ),
        ("CREATE INDEX burn ON notes_data(block)", "plain index"),
        (
            "CREATE INDEX burn ON notes_docsize(sz)",
            "index on another shadow table",
        ),
        (
            "CREATE INDEX burn ON NOTES_Idx(term)",
            "index named in another case",
        ),
        (
            "CREATE INDEX burn ON notes_data(id) WHERE length(hex(zeroblob(10))) > 0",
            "partial index",
        ),
        (
            "CREATE TRIGGER burn AFTER INSERT ON notes_data BEGIN SELECT 1; END",
            "trigger",
        ),
        (
            "CREATE TEMP TRIGGER burn AFTER INSERT ON main.notes_data BEGIN SELECT 1; END",
            "temp trigger",
        ),
    ] {
        // Not a gadget's connection: the gadget's statements cannot create
        // the index, but a database made by an older host can hold it.
        let conn = Connection::open_in_memory().expect("an in-memory database opens");
        conn.execute_batch("CREATE VIRTUAL TABLE notes USING fts5(body)")
            .expect("the index is created");
        let created = conn.execute_batch(object);
        created.unwrap_or_else(|error| panic!("{kind} was refused: {error}"));

        assert!(
            !bounded_by_size(&conn, "notes").expect("the check runs"),
            "{kind}"
        );
    }
}

/// What FTS5 keeps on its own shadow tables, and an index on anything else,
/// is no reason to refuse the time.
#[test]
fn what_is_not_on_a_shadow_table_leaves_the_rebuild_bounded() {
    let schema = "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT); \
                  CREATE INDEX docs_body ON docs(length(body)); \
                  CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content_rowid='id'); \
                  CREATE TABLE notes_extra (id INTEGER PRIMARY KEY); \
                  CREATE INDEX extra_id ON notes_extra(id); \
                  CREATE TRIGGER docs_after AFTER INSERT ON docs BEGIN SELECT 1; END";
    assert!(bounded(schema, "notes"));
    // The shadow tables of an index with its own content have automatic
    // indexes, which carry no text of their own.
    assert!(bounded(
        "CREATE VIRTUAL TABLE notes USING fts5(body)",
        "notes"
    ));
}

#[test]
fn foreign_keys_that_name_anything_else_leave_the_rebuild_bounded() {
    let schema = "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT); \
                  CREATE TABLE child (id REFERENCES docs(id) ON DELETE CASCADE); \
                  CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content_rowid='id'); \
                  CREATE TABLE other (id REFERENCES notes_x(id)); \
                  CREATE TABLE grandchild (id REFERENCES child(id))";
    assert!(bounded(schema, "notes"));
}

#[test]
fn content_in_the_other_schema_is_not_the_content_of_the_table() {
    let schema = "CREATE TEMP TABLE docs (id INTEGER PRIMARY KEY, body TEXT); \
                  CREATE VIRTUAL TABLE notes USING fts5(body, content='docs')";
    let conn = gadget_connection();
    let _created = conn.execute_batch(schema);
    assert!(!bounded_by_size(&conn, "notes").expect("the check runs"));
}

// =========================================================
// The stored text of a table
// =========================================================

/// SQLite refuses to create some of these tables, so the database tests
/// above cannot reach the reader's refusals of them.
#[test]
fn the_reader_of_a_tables_text_turns_down_what_it_cannot_read() {
    let unreadable = [
        "CREATE VIRTUAL TABLE t USING fts5(a, content='x', content='y')",
        "CREATE VIRTUAL TABLE t USING fts5(a, content='x', CONTENT=\"y\")",
        "CREATE VIRTUAL TABLE t USING fts5(a, content='x",
        "CREATE VIRTUAL TABLE t USING fts5(a, 'b",
        "CREATE VIRTUAL TABLE t USING fts5(a, b",
        "CREATE VIRTUAL TABLE t USING fts5(a, content=)",
        "CREATE VIRTUAL TABLE t USING fts5(a, content=x y)",
        "CREATE VIRTUAL TABLE t USING fts5",
        "CREATE VIRTUAL TABLE t USING fts5x(a)",
        "CREATE TABLE t (a)",
        "CREATE VIRTUAL TABLE USING fts5(a)",
    ];
    for sql in unreadable {
        assert_eq!(fts5_content(sql), None, "{sql}");
    }
}

#[test]
fn the_reader_of_a_tables_text_finds_the_content_option_and_nothing_else() {
    for (sql, content) in [
        ("CREATE VIRTUAL TABLE t USING fts5(a)", None),
        ("CREATE VIRTUAL TABLE t USING fts5(a, content='')", None),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a, content='x')",
            Some("x"),
        ),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a, Content = x)",
            Some("x"),
        ),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a, content='it''s')",
            Some("it's"),
        ),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a, content_rowid='id')",
            None,
        ),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a, contentless_delete=1)",
            None,
        ),
        ("CREATE VIRTUAL TABLE t USING fts5(content, a)", None),
        // A quoted word is a column, whatever it is called.
        ("CREATE VIRTUAL TABLE t USING fts5(\"content\", a)", None),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a, tokenize = 'unicode61 tokenchars ''-,''')",
            None,
        ),
        (
            "CREATE VIRTUAL TABLE t USING fts5(a UNINDEXED, b, content='x')",
            Some("x"),
        ),
    ] {
        assert_eq!(fts5_content(sql), Some(content.map(str::to_owned)), "{sql}");
    }
}

#[test]
fn only_a_non_empty_prefix_of_content_names_the_option() {
    for key in ["c", "Co", "CONTENT", "conten"] {
        assert!(names_content(key), "{key}");
    }
    for key in [
        "",
        "contents",
        "content_rowid",
        "x",
        "columnsize",
        "cont ent",
    ] {
        assert!(!names_content(key), "{key}");
    }
}
