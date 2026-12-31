// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What `restrict` does to deleted content
//
// The tests read the database file itself. Each first finds its
// content there, so a search that finds nothing after the delete
// means something.
// =========================================================

use std::path::{Path, PathBuf};

use rusqlite::Connection;

const SHORT: &str = "short-secret-7f3a";
const LONG_MARK: &str = "long-secret-9c1d|";
const TRIGGERED: &str = "trigger-secret-52be";

/// A gadget's connection to a file in WAL mode, as the host opens one.
fn gadget_database(dir: &tempfile::TempDir) -> (Connection, PathBuf) {
    let path = dir.path().join("storage.sqlite3");
    let mut conn = Connection::open(&path).expect("the database opens");
    conn.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))
        .expect("switch to WAL");
    crate::confine::confine_connection(&mut conn).expect("the confinement installs");
    crate::restrict(&mut conn).expect("the gadget's rules install");
    (conn, path)
}

/// Copies the WAL into the file and empties it. It runs on a connection
/// of its own, as the gadget's refuses the pragma.
fn checkpoint(path: &Path) {
    let busy: i64 = Connection::open(path)
        .expect("a second connection opens")
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
        .expect("the checkpoint runs");
    assert_eq!(busy, 0);
}

/// Whether `content` is anywhere in the database file after a checkpoint.
fn in_the_file(path: &Path, content: &str) -> bool {
    checkpoint(path);
    let bytes = std::fs::read(path).expect("read the database file");
    bytes
        .windows(content.len())
        .any(|window| window == content.as_bytes())
}

/// A short text, a text long enough for overflow pages, and a row that a
/// trigger deletes with its entry. Entry 3 stays, so the deletes leave
/// pages in use.
fn fill(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE entry (id INTEGER PRIMARY KEY, body TEXT NOT NULL);
         CREATE TABLE part (entry_id INTEGER NOT NULL, body TEXT NOT NULL);
         CREATE TRIGGER entry_deleted AFTER DELETE ON entry
           BEGIN DELETE FROM part WHERE entry_id = OLD.id; END;",
    )
    .expect("create the schema");
    conn.execute(
        "INSERT INTO entry VALUES (1, ?1), (2, ?2), (3, 'stays')",
        [
            SHORT.to_owned(),
            LONG_MARK.repeat(20 * 1024 / LONG_MARK.len()),
        ],
    )
    .expect("insert the entries");
    conn.execute("INSERT INTO part VALUES (3, 'stays'), (1, ?1)", [TRIGGERED])
        .expect("insert the parts");
}

#[track_caller]
fn assert_all_in_the_file(path: &Path, expected: bool) {
    for content in [SHORT, LONG_MARK, TRIGGERED] {
        assert_eq!(in_the_file(path, content), expected, "{content}");
    }
}

#[test]
fn deleted_rows_are_overwritten_in_the_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (conn, path) = gadget_database(&dir);
    fill(&conn);
    assert_all_in_the_file(&path, true);

    conn.execute("DELETE FROM entry WHERE id < 3", [])
        .expect("delete");

    assert_all_in_the_file(&path, false);
}

/// SQLite empties a table without a WHERE clause by freeing its pages, a
/// path of its own.
#[test]
fn an_emptied_table_is_overwritten_in_the_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (conn, path) = gadget_database(&dir);
    fill(&conn);
    conn.execute_batch("DROP TRIGGER entry_deleted")
        .expect("without its trigger, SQLite truncates the table");
    assert_all_in_the_file(&path, true);

    conn.execute_batch("DELETE FROM entry; DELETE FROM part;")
        .expect("delete");

    assert_all_in_the_file(&path, false);
}

#[test]
fn a_row_deleted_after_a_vacuum_is_overwritten_in_the_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (mut conn, path) = gadget_database(&dir);
    fill(&conn);
    crate::vacuum::vacuum(&mut conn).expect("the VACUUM runs");
    assert_all_in_the_file(&path, true);

    conn.execute("DELETE FROM entry WHERE id < 3", [])
        .expect("delete");

    assert_all_in_the_file(&path, false);
}

/// A gadget cannot switch the overwriting off, nor read the setting.
#[test]
fn a_gadget_is_refused_the_secure_delete_pragma() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (conn, _path) = gadget_database(&dir);

    for sql in [
        "PRAGMA secure_delete",
        "PRAGMA secure_delete = OFF",
        "PRAGMA secure_delete = FAST",
        "SELECT * FROM pragma_secure_delete",
    ] {
        let refused = conn.execute_batch(sql).expect_err(sql);
        assert!(
            refused.to_string().contains("not authorized"),
            "{sql}: {refused}"
        );
    }
}

/// A full-text index keeps a deleted word in its own segments, whatever
/// `secure_delete` says, until FTS5's option of the same name is on.
#[test]
fn a_gadget_can_have_a_full_text_index_overwrite_a_deleted_word() {
    const WORD: &str = "indexedsecret4b1e";
    let dir = tempfile::tempdir().expect("create temp dir");
    let (conn, path) = gadget_database(&dir);
    conn.execute_batch(
        "CREATE VIRTUAL TABLE note USING fts5(body);
         INSERT INTO note(note, rank) VALUES ('secure-delete', 1);",
    )
    .expect("create the index");
    conn.execute(
        "INSERT INTO note (rowid, body) VALUES (1, ?1), (2, 'stays')",
        [WORD],
    )
    .expect("insert the notes");
    assert!(in_the_file(&path, WORD));

    conn.execute("DELETE FROM note WHERE rowid = 1", [])
        .expect("delete");

    assert!(!in_the_file(&path, WORD));
}
