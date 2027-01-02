// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rusqlite::{Connection, ErrorCode};

use super::{CHUNK_BYTES, Stored, Writer, keys};
use crate::failure::{SqlFailure, classify};
use crate::policy::with_private_tables;

const MIB: usize = 1024 * 1024;

/// A gadget's connection with the blob tables, opened in the host's order.
fn gadget_connection() -> Connection {
    let mut conn = Connection::open_in_memory().expect("an in-memory database opens");
    crate::confine::confine_connection(&mut conn).expect("the confinement installs");
    super::create_tables(&mut conn).expect("the tables are created");
    crate::restrict(&mut conn).expect("the gadget's rules install");
    conn
}

fn max_pages(conn: &mut Connection) -> u64 {
    crate::size::as_host(conn, super::max_pages).expect("read the bound")
}

/// Runs `work` as the host's blob calls do.
fn private<T>(conn: &mut Connection, work: impl FnOnce(&Connection) -> anyhow::Result<T>) -> T {
    with_private_tables(conn, work).expect("the blob call works")
}

/// Bytes that differ between neighbouring chunks.
fn content(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at % 251) as u8).collect()
}

fn put(conn: &mut Connection, key: &str, bytes: &[u8], piece: usize) -> anyhow::Result<()> {
    let max_pages = max_pages(conn);
    with_private_tables(conn, |conn| {
        let mut writer = Writer::create(conn, max_pages, key)?;
        for piece in bytes.chunks(piece) {
            writer.append(conn, piece)?;
        }
        writer.finish(conn)
    })
}

fn find(conn: &mut Connection, key: &str) -> Option<Stored> {
    private(conn, |conn| super::find(conn, key))
}

fn read(conn: &mut Connection, blob: Stored, offset: u64, max_bytes: usize) -> Option<Vec<u8>> {
    private(conn, |conn| super::read(conn, &blob, offset, max_bytes))
}

fn delete(conn: &mut Connection, key: &str) -> bool {
    private(conn, |conn| super::delete(conn, key))
}

fn count(conn: &mut Connection, table: &str) -> i64 {
    private(conn, |conn| {
        Ok(
            conn.query_row(&format!("SELECT count(*) FROM main.{table}"), [], |row| {
                row.get(0)
            })?,
        )
    })
}

/// The rows of both blob tables.
fn rows(conn: &mut Connection) -> (i64, i64) {
    (
        count(conn, "torchsnap_blob"),
        count(conn, "torchsnap_blob_chunk"),
    )
}

fn failure(error: &anyhow::Error) -> SqlFailure {
    classify(error.as_ref())
}

fn assert_round_trip(length: usize, piece: usize) {
    let mut conn = gadget_connection();
    let bytes = content(length);

    put(&mut conn, "key", &bytes, piece).expect("put");

    let blob = find(&mut conn, "key").expect("stored");
    assert_eq!(blob.size, length as u64, "{length} in {piece}");
    let mut back = Vec::new();
    loop {
        let part = read(&mut conn, blob, back.len() as u64, 3 * MIB + 5).expect("still there");
        if part.is_empty() {
            break;
        }
        back.extend_from_slice(&part);
    }
    assert!(back == bytes, "{length} in {piece}: {} back", back.len());
    assert_eq!(
        count(&mut conn, "torchsnap_blob_chunk"),
        length.div_ceil(CHUNK_BYTES) as i64,
        "{length} in {piece}"
    );
}

// The lengths lie around one and two chunks, so this test and the ones below
// that cross a chunk hold MiBs, all of them in memory.
#[test]
fn content_of_any_size_comes_back_however_it_was_written() {
    for (length, piece) in [
        (0, 1),
        (1, 1),
        (MIB - 1, 8 * 1024),
        (MIB, MIB),
        (MIB + 1, 8 * 1024),
        // One piece of several chunks, and pieces that end inside one.
        (2 * MIB + 1, 3 * MIB),
        (2 * MIB + 1, 700_000),
    ] {
        assert_round_trip(length, piece);
    }
}

#[test]
fn a_read_touches_only_the_chunks_it_covers() {
    let mut conn = gadget_connection();
    let bytes = content(2 * MIB + 1);
    put(&mut conn, "key", &bytes, 3 * MIB).expect("put");
    let blob = find(&mut conn, "key").expect("stored");
    private(&mut conn, |conn| {
        Ok(conn.execute(
            "UPDATE main.torchsnap_blob_chunk SET data = x'00' WHERE position IN (0, 2)",
            [],
        )?)
    });

    let part = read(&mut conn, blob, MIB as u64 + 7, MIB - 7).expect("still there");

    assert!(part == bytes[MIB + 7..2 * MIB]);
}

#[test]
fn a_read_past_the_end_is_empty_and_one_of_a_deleted_blob_is_none() {
    let mut conn = gadget_connection();
    put(&mut conn, "key", b"0123456789", 4).expect("put");
    let blob = find(&mut conn, "key").expect("stored");

    assert_eq!(read(&mut conn, blob, 8, 100), Some(b"89".to_vec()));
    assert_eq!(read(&mut conn, blob, 10, 100), Some(Vec::new()));
    assert_eq!(read(&mut conn, blob, u64::MAX, 100), Some(Vec::new()));

    delete(&mut conn, "key");

    assert_eq!(read(&mut conn, blob, 0, 100), None);
    assert_eq!(read(&mut conn, blob, 10, 100), None);

    // The next blob under the key is another one to an old handle.
    put(&mut conn, "key", b"abcdefghij", 4).expect("put");
    assert_eq!(read(&mut conn, blob, 0, 100), None);
}

#[test]
fn a_taken_key_and_a_key_of_a_wrong_length_are_refused() {
    let mut conn = gadget_connection();
    let longest = "k".repeat(128);
    put(&mut conn, &longest, b"a", 1).expect("128 bytes are a key");

    let taken = put(&mut conn, &longest, b"b", 1).expect_err("taken");
    assert!(
        matches!(failure(&taken), SqlFailure::Constraint(_)),
        "{taken:#}"
    );
    for key in [String::new(), "k".repeat(129), "é".repeat(65)] {
        let refused = put(&mut conn, &key, b"a", 1).expect_err(&key);
        assert!(
            matches!(failure(&refused), SqlFailure::InvalidStatement(_)),
            "{refused:#}"
        );
    }
    assert_eq!(rows(&mut conn), (1, 1));
}

#[test]
fn an_unfinished_blob_is_not_found_and_discard_removes_it() {
    let mut conn = gadget_connection();
    let max_pages = max_pages(&mut conn);
    let writer = private(&mut conn, |conn| {
        let mut writer = Writer::create(conn, max_pages, "key")?;
        writer.append(conn, &content(MIB + 1))?;
        Ok(writer)
    });

    assert_eq!(find(&mut conn, "key"), None);
    assert_eq!(rows(&mut conn), (1, 1));

    private(&mut conn, |conn| writer.discard(conn));

    assert_eq!(rows(&mut conn), (0, 0));
}

#[test]
fn delete_removes_row_and_chunks_and_tells_whether_there_was_one() {
    let mut conn = gadget_connection();
    put(&mut conn, "key", &content(MIB + 1), MIB).expect("put");

    assert!(delete(&mut conn, "key"));
    assert_eq!(rows(&mut conn), (0, 0));
    assert!(!delete(&mut conn, "key"));
}

#[test]
fn delete_removes_the_chunks_with_foreign_keys_off() {
    let mut conn = gadget_connection();
    conn.execute_batch("PRAGMA foreign_keys = OFF")
        .expect("a gadget may switch them off");
    put(&mut conn, "key", &content(MIB + 1), MIB).expect("put");

    delete(&mut conn, "key");

    assert_eq!(rows(&mut conn), (0, 0));
}

#[test]
fn a_blob_deleted_while_it_is_written_leaves_no_chunk() {
    for written_before in [0, MIB + 1] {
        let mut conn = gadget_connection();
        let max_pages = max_pages(&mut conn);
        let mut writer = private(&mut conn, |conn| {
            let mut writer = Writer::create(conn, max_pages, "key")?;
            writer.append(conn, &content(written_before))?;
            Ok(writer)
        });
        delete(&mut conn, "key");

        let appended =
            with_private_tables(&mut conn, |conn| writer.append(conn, &content(MIB + 1)));
        let finished = with_private_tables(&mut conn, |conn| writer.finish(conn));

        appended.expect_err("the blob is gone");
        finished.expect_err("the writer is unusable");
        assert_eq!(rows(&mut conn), (0, 0));
    }
}

#[test]
fn finish_fails_for_a_deleted_blob_that_has_nothing_left_to_write() {
    let mut conn = gadget_connection();
    let max_pages = max_pages(&mut conn);
    let writer = private(&mut conn, |conn| Writer::create(conn, max_pages, "key"));
    delete(&mut conn, "key");

    with_private_tables(&mut conn, |conn| writer.finish(conn)).expect_err("the blob is gone");
}

/// The free pages of `conn`'s database under its bound.
fn free_pages(conn: &mut Connection) -> u64 {
    let pragma = |conn: &Connection, name: &str| -> u64 {
        let value: i64 = conn
            .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
            .expect("read the pragma");
        u64::try_from(value).expect("a count of pages is positive")
    };
    max_pages(conn) - pragma(conn, "page_count") + pragma(conn, "freelist_count")
}

#[test]
fn a_write_stops_at_the_reserve_and_leaves_room_to_delete() {
    let mut conn = gadget_connection();
    crate::size::as_host(&mut conn, |conn| crate::size::bound(conn, 4 * MIB as u64))
        .expect("bound the database");
    // 4 MiB in pages of 4 KiB.
    assert_eq!(max_pages(&mut conn), 1024);
    conn.execute_batch("BEGIN").expect("begin");
    let mut stored = 0;
    let full = loop {
        match put(&mut conn, &stored.to_string(), &content(MIB), MIB) {
            Ok(()) => stored += 1,
            Err(error) => break error,
        }
        assert!(stored < 4, "4 MiB hold no 4 blobs of 1 MiB");
    };

    assert_eq!(failure(&full), SqlFailure::Full);
    assert!(!conn.is_autocommit(), "the transaction stays open");
    // 1 MiB of 4 KiB pages is what the reserve keeps at this size.
    assert!(free_pages(&mut conn) >= 256, "{}", free_pages(&mut conn));

    assert!(delete(&mut conn, "0"));
    delete(&mut conn, &stored.to_string());
    put(&mut conn, "again", &content(MIB), MIB).expect("the room is back");
}

#[test]
fn a_writer_whose_append_failed_cannot_finish() {
    let mut conn = gadget_connection();
    crate::size::as_host(&mut conn, |conn| crate::size::bound(conn, 3 * MIB as u64))
        .expect("bound the database");
    put(&mut conn, "old", &content(64 * 1024), MIB).expect("put");
    let max_pages = max_pages(&mut conn);
    let mut writer = private(&mut conn, |conn| Writer::create(conn, max_pages, "key"));

    let appended = with_private_tables(&mut conn, |conn| writer.append(conn, &content(2 * MIB)));
    delete(&mut conn, "old");
    let again = with_private_tables(&mut conn, |conn| writer.append(conn, b"a"));
    let finished = with_private_tables(&mut conn, |conn| writer.finish(conn));

    assert_eq!(failure(&appended.expect_err("too much")), SqlFailure::Full);
    // There is room again, so only the failed append can refuse these.
    for later in [again, finished] {
        let refused = later.expect_err("unusable");
        assert!(
            matches!(failure(&refused), SqlFailure::InvalidStatement(_)),
            "{refused:#}"
        );
    }
    assert_eq!(rows(&mut conn), (0, 0));
}

/// Fills the bounded database of `conn` with the gadget's own rows until no
/// blob has room.
fn fill_to_the_reserve(conn: &mut Connection) {
    conn.execute_batch("CREATE TABLE filler (body BLOB)")
        .expect("create");
    while free_pages(conn) > 200 {
        conn.execute_batch("INSERT INTO filler VALUES (zeroblob(65536))")
            .expect("insert");
    }
}

#[test]
fn a_finish_that_fails_leaves_the_key_free() {
    let mut conn = gadget_connection();
    crate::size::as_host(&mut conn, |conn| crate::size::bound(conn, 2 * MIB as u64))
        .expect("bound the database");
    fill_to_the_reserve(&mut conn);

    let full = put(&mut conn, "key", &content(4 * 1024), 4 * 1024).expect_err("no room");

    assert_eq!(failure(&full), SqlFailure::Full);
    assert_eq!(rows(&mut conn), (0, 0));
    conn.execute_batch("DELETE FROM filler").expect("make room");
    put(&mut conn, "key", &content(4 * 1024), 4 * 1024).expect("the key is free");
}

#[test]
fn the_room_check_keeps_one_percent_and_at_least_a_mebibyte() {
    let mut conn = gadget_connection();
    let used = max_pages(&mut conn) - free_pages(&mut conn);
    let room = |conn: &mut Connection, max_pages: u64, bytes: u64| {
        with_private_tables(conn, |conn| super::check_room(conn, max_pages, bytes))
    };
    // A page of 4 096 bytes holds 4 092 of a chunk.
    for (max_pages, bytes) in [
        // 257 pages for the chunk and 256 for the reserve of 1 MiB.
        (used + 257 + 256, MIB as u64),
        // 1 % of 100 000 pages is the reserve.
        (100_000, (100_000 - used - 1_000) * 4_092),
    ] {
        room(&mut conn, max_pages, bytes).expect("just fits");
        let full = room(&mut conn, max_pages - 1, bytes).expect_err("one page short");
        assert_eq!(failure(&full), SqlFailure::Full);
    }
}

#[test]
fn a_blob_call_leaves_the_gadgets_last_insert_rowid() {
    let mut conn = gadget_connection();
    conn.execute_batch(
        "CREATE TABLE notes (body TEXT);
         INSERT INTO notes (rowid, body) VALUES (7, 'a')",
    )
    .expect("the gadget's own insert");

    put(&mut conn, "key", b"abc", 3).expect("put");

    assert_eq!(conn.last_insert_rowid(), 7);
}

#[test]
fn creating_the_tables_again_keeps_the_blobs() {
    let mut conn = Connection::open_in_memory().expect("an in-memory database opens");
    super::create_tables(&mut conn).expect("first");
    conn.execute_batch("INSERT INTO torchsnap_blob (id, key, size) VALUES (1, 'k', 0)")
        .expect("insert");

    super::create_tables(&mut conn).expect("second");

    let kept: i64 = conn
        .query_row("SELECT count(*) FROM torchsnap_blob", [], |row| row.get(0))
        .expect("count");
    assert_eq!(kept, 1);
}

#[test]
fn a_vacuum_with_blobs_keeps_them() {
    let mut conn = gadget_connection();
    let bytes = content(MIB + 1);
    put(&mut conn, "gone", &bytes, MIB).expect("put");
    put(&mut conn, "kept", &bytes, MIB).expect("put");
    delete(&mut conn, "gone");

    crate::vacuum::vacuum(&mut conn).expect("the VACUUM runs");

    let blob = find(&mut conn, "kept").expect("stored");
    assert!(read(&mut conn, blob, 0, 2 * MIB) == Some(bytes));
}

#[test]
fn a_gadget_sees_the_tables_in_the_schema() {
    let conn = gadget_connection();
    let mut statement = conn
        .prepare("SELECT name FROM sqlite_schema WHERE name LIKE 'torchsnap%' ORDER BY name")
        .expect("a gadget reads the schema");
    let names: Vec<String> = statement
        .query_map([], |row| row.get(0))
        .expect("query")
        .collect::<rusqlite::Result<_>>()
        .expect("names");

    assert_eq!(
        names,
        [
            "torchsnap_blob",
            "torchsnap_blob_chunk",
            "torchsnap_blob_deleted"
        ]
    );
}

/// Runs `sql` under the gadget's rules and expects them to refuse it.
#[track_caller]
fn assert_refused(conn: &Connection, sql: &str) {
    let error = conn.execute_batch(sql).expect_err(sql);
    let code = match &error {
        rusqlite::Error::SqliteFailure(failure, _) => failure.code,
        rusqlite::Error::SqlInputError { error, .. } => error.code,
        other => panic!("{sql}: {other}"),
    };
    assert_eq!(
        code,
        ErrorCode::AuthorizationForStatementDenied,
        "{sql}: {error}"
    );
}

#[test]
fn a_gadgets_sql_may_not_name_the_blob_tables() {
    let conn = gadget_connection();
    conn.execute_batch("CREATE TABLE mine (k TEXT)")
        .expect("the gadget's own table");
    for sql in [
        "SELECT key FROM torchsnap_blob",
        "SELECT count(*) FROM torchsnap_blob_chunk",
        "SELECT key FROM ToRcHsNaP_BlOb",
        "INSERT INTO torchsnap_blob (key) VALUES ('a')",
        "UPDATE torchsnap_blob SET size = 0",
        "DELETE FROM torchsnap_blob",
        "DELETE FROM torchsnap_blob_chunk",
        "DROP TABLE torchsnap_blob",
        "DROP TRIGGER torchsnap_blob_deleted",
        "ALTER TABLE torchsnap_blob RENAME TO other",
        "ALTER TABLE torchsnap_blob ADD COLUMN x",
        "CREATE INDEX mine_index ON torchsnap_blob (size)",
        "CREATE TRIGGER mine_trigger AFTER INSERT ON torchsnap_blob BEGIN SELECT 1; END",
        "CREATE TEMP TRIGGER mine_trigger AFTER INSERT ON torchsnap_blob BEGIN SELECT 1; END",
        "CREATE TRIGGER torchsnap_blob_mine AFTER INSERT ON mine BEGIN SELECT 1; END",
        "CREATE INDEX torchsnap_blob_index ON mine (k)",
        "CREATE TABLE torchsnap_blob_mine (k)",
        "CREATE TEMP TABLE torchsnap_blob (k)",
        "CREATE TEMP TRIGGER torchsnap_blob_deleted AFTER DELETE ON mine BEGIN SELECT 1; END",
        "CREATE VIEW Torchsnap_Blob_view AS SELECT 1",
        "CREATE VIRTUAL TABLE torchsnap_blob_search USING fts5(body)",
        "CREATE VIEW v AS SELECT key FROM torchsnap_blob; SELECT * FROM v",
        "CREATE TRIGGER t AFTER INSERT ON mine BEGIN DELETE FROM torchsnap_blob; END;
         INSERT INTO mine VALUES ('a')",
    ] {
        assert_refused(&conn, sql);
    }
}

#[test]
fn a_migration_may_not_name_the_blob_tables() {
    let mut conn = gadget_connection();

    let refused = crate::migrate::run(
        &mut conn,
        &[("001", "CREATE INDEX mine ON torchsnap_blob (size)")],
        &|| false,
    )
    .expect_err("refused");

    assert!(
        format!("{refused:#}").contains("not authorized"),
        "{refused:#}"
    );
}

#[test]
fn maintenance_of_a_gadgets_own_tables_still_works() {
    let mut conn = gadget_connection();
    put(&mut conn, "key", b"abc", 3).expect("put");
    conn.execute_batch(
        "CREATE TABLE mine (k TEXT UNIQUE);
         INSERT INTO mine VALUES ('a');
         ANALYZE;
         REINDEX;
         PRAGMA quick_check;
         ALTER TABLE mine ADD COLUMN n INTEGER CHECK (n > 0);
         ALTER TABLE mine RENAME COLUMN k TO key;
         ALTER TABLE mine RENAME TO yours;
         DROP TABLE yours;",
    )
    .expect("a gadget maintains its own tables");
}

#[test]
fn an_own_table_cannot_take_the_name_of_a_blob_table() {
    let conn = gadget_connection();
    conn.execute_batch("CREATE TABLE mine (k)").expect("create");

    let refused = conn
        .execute_batch("ALTER TABLE mine RENAME TO torchsnap_blob")
        .expect_err("the name is taken");

    assert!(refused.to_string().contains("torchsnap_blob"), "{refused}");
}

/// SQLite names only the old table to the authorizer, so the rename goes
/// through (ADR 190).
#[test]
fn an_own_table_that_was_renamed_to_a_free_reserved_name_is_out_of_reach() {
    let conn = gadget_connection();
    conn.execute_batch("CREATE TABLE mine (k)").expect("create");

    conn.execute_batch("ALTER TABLE mine RENAME TO torchsnap_blob_x")
        .expect("the rename goes through");

    for sql in [
        "SELECT k FROM torchsnap_blob_x",
        "INSERT INTO torchsnap_blob_x VALUES ('a')",
        "DROP TABLE torchsnap_blob_x",
        "ALTER TABLE torchsnap_blob_x RENAME TO mine",
    ] {
        assert_refused(&conn, sql);
    }
}

/// A gadget's table that points at the blob keys, with one row for the
/// stored blob "key" and `trigger` on the table's deletes.
fn pointing_at_the_blobs(trigger: Option<&str>) -> Connection {
    let mut conn = gadget_connection();
    put(&mut conn, "key", b"abc", 3).expect("put");
    conn.execute_batch(
        "CREATE TABLE mine (k TEXT REFERENCES torchsnap_blob(key) ON DELETE CASCADE);
         CREATE TABLE log (x);",
    )
    .expect("a gadget may declare the key");
    // The gadget's rules refuse the look at the parent table an insert
    // makes, so the row goes in unchecked.
    conn.execute_batch(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO mine VALUES ('key');
         PRAGMA foreign_keys = ON;",
    )
    .expect("insert");
    if let Some(body) = trigger {
        conn.execute_batch(&format!(
            "CREATE TRIGGER on_mine AFTER DELETE ON mine BEGIN {body}; END"
        ))
        .expect("create the trigger");
    }
    conn
}

#[test]
fn a_trigger_the_hosts_delete_fires_keeps_the_gadgets_rules() {
    for body in [
        "INSERT INTO log VALUES (sqlite_compileoption_used('THREADSAFE'))",
        "INSERT INTO log SELECT count(*) FROM torchsnap_blob_chunk",
        "DELETE FROM torchsnap_blob_chunk",
    ] {
        let mut conn = pointing_at_the_blobs(Some(body));

        let deleted = with_private_tables(&mut conn, |conn| super::delete(conn, "key"));

        let refused = format!("{:#}", deleted.expect_err(body));
        assert!(
            refused.contains("not authorized") || refused.contains("prohibited"),
            "{body}: {refused}"
        );
        assert!(find(&mut conn, "key").is_some(), "{body}");
    }
}

#[test]
fn a_foreign_key_onto_the_blobs_takes_the_gadgets_row_along() {
    let mut conn = pointing_at_the_blobs(None);

    assert!(delete(&mut conn, "key"));

    let left: i64 = conn
        .query_row("SELECT count(*) FROM mine", [], |row| row.get(0))
        .expect("count");
    assert_eq!(left, 0);
}

#[test]
fn the_gadgets_rules_hold_again_after_a_failed_blob_call() {
    let mut conn = gadget_connection();

    with_private_tables(&mut conn, |_| -> anyhow::Result<()> {
        anyhow::bail!("the call failed")
    })
    .expect_err("the failure arrives");

    assert_refused(&conn, "SELECT key FROM torchsnap_blob");
}

#[test]
fn a_page_of_keys_holds_at_most_its_limit_and_the_next_starts_after_it() {
    let mut conn = gadget_connection();
    for key in ["c", "a", "e", "b", "d"] {
        put(&mut conn, key, b"x", 1).expect("put");
    }
    let mut page = |after| private(&mut conn, |conn| keys(conn, after, 2));

    assert_eq!(page(None), ["a", "b"]);
    assert_eq!(page(Some("b")), ["c", "d"]);
    assert_eq!(page(Some("d")), ["e"]);
    assert_eq!(page(Some("e")), Vec::<String>::new());
}
