// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the tests of the database share: the fake's database with the
//! gadget's migration, copies to store and what is read back.

use std::io::Read;
use std::path::Path;

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::sql_storage::{self, BeginMode, SqlHandle, SqlValue};
use torchsnap_gadget_sdk::testing;

use crate::{history, record};

/// A time the tests copy at. Each test moves on from it itself.
pub const NOW: i64 = 1_800_000_000;

pub const DAY: i64 = 86_400;

/// A fresh database with the gadget's migration and its size bound.
pub fn database() -> SqlHandle {
    testing::fakes()
        .load_manifest(Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the manifest loads");
    sql_storage::connection()
}

/// A database like [`database`] that may only grow to `max_size`.
pub fn small_database(max_size: &str) -> SqlHandle {
    let dir = small_gadget(max_size);
    testing::fakes()
        .load_manifest(dir.path())
        .expect("the manifest loads");
    sql_storage::connection()
}

/// A copy of the gadget's manifest and migration in which the database may
/// only grow to `max_size`.
pub fn small_gadget(max_size: &str) -> tempfile::TempDir {
    let gadget = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(gadget.join("manifest.toml")).expect("the manifest");
    let small = manifest.replace("\"4 GiB\"", &format!("\"{max_size}\""));
    assert_ne!(manifest, small, "the bound was replaced");

    let dir = tempfile::tempdir().expect("create temp dir");
    std::fs::write(dir.path().join("manifest.toml"), small).expect("write the manifest");
    std::fs::create_dir(dir.path().join("migrations")).expect("create the folder");
    std::fs::copy(
        gadget.join("migrations/001_init.sql"),
        dir.path().join("migrations/001_init.sql"),
    )
    .expect("copy the migration");
    dir
}

pub fn text(text: &str) -> ClipItem {
    ClipItem::text(text)
}

pub fn content(format: ClipFormat, bytes: &[u8]) -> ClipItem {
    ClipItem::new(format, Blob::from_bytes(bytes))
}

/// The id of the entry at the front.
pub fn newest(db: &SqlHandle) -> String {
    column(
        db,
        "SELECT id FROM clipboard_entries ORDER BY seq DESC LIMIT 1",
    )
    .remove(0)
}

/// Records a copy and returns the id of its entry.
pub fn copy(db: &SqlHandle, now: i64, contents: &[ClipItem]) -> String {
    record::record(db, contents, None, now).expect("the copy is recorded");
    newest(db)
}

pub fn copy_text(db: &SqlHandle, now: i64, copied: &str) -> String {
    copy(db, now, &[text(copied)])
}

/// The titles of the entries `query` finds, in the order of the list.
pub fn found(db: &SqlHandle, query: &str) -> Vec<String> {
    history::matching_seqs(db, query)
        .unwrap_or_else(|error| panic!("query {query:?} failed: {error}"))
        .into_iter()
        .map(|seq| {
            db.query_one(
                "SELECT title FROM clipboard_entries WHERE seq = ?1",
                &[SqlValue::from(seq)],
            )
            .expect("read the title")
            .expect("the key names an entry")
            .text(0)
            .expect("a title is text")
            .to_owned()
        })
        .collect()
}

/// The first column of each row of `sql`, as text.
pub fn column(db: &SqlHandle, sql: &str) -> Vec<String> {
    db.query(sql, &[])
        .expect("the query runs")
        .iter()
        .map(|row| row.text(0).expect("a text column").to_owned())
        .collect()
}

pub fn number(db: &SqlHandle, sql: &str) -> i64 {
    db.query_one(sql, &[])
        .expect("the query runs")
        .and_then(|row| row.integer(0))
        .expect("one number")
}

/// Removes a blob and leaves its rows, as no statement of the gadget does.
pub fn drop_blob(db: &SqlHandle, key: &str) {
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    transaction.delete_blob(key).expect("delete the blob");
    transaction.commit().expect("commit");
}

/// The content of one format of an entry, `None` without its blob.
pub fn blob_of(db: &SqlHandle, id: &str, format: ClipFormat) -> Option<Vec<u8>> {
    let blob = db
        .open_blob(&history::blob_key(id, format))
        .expect("open the blob")?;
    let mut bytes = Vec::new();
    blob.reader()
        .read_to_end(&mut bytes)
        .expect("read the blob");
    Some(bytes)
}

/// FTS5's own check of both indexes against the table they index.
pub fn assert_in_step(db: &SqlHandle) {
    for index in ["clipboard_words", "clipboard_fragments"] {
        db.execute(
            &format!("INSERT INTO {index} ({index}, rank) VALUES ('integrity-check', 1)"),
            &[],
        )
        .unwrap_or_else(|error| panic!("{index} is out of step: {error}"));
    }
}
