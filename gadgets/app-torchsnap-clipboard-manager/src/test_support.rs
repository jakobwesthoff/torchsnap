// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the tests of the database share: the fake's database with the
//! gadget's migration, copies to store, what is read back and what the fake
//! says of a picture.

use std::io::Read;
use std::path::Path;

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::images::{ImageError, ImageFormat, ImageInfo, ImageSize};
use torchsnap_gadget_sdk::sql_storage::{self, BeginMode, SqlError, SqlHandle, SqlValue};
use torchsnap_gadget_sdk::testing::{self, Fakes};

use crate::describe::Kind;
use crate::history::{ENTRIES_PER_PART, delete_part, expired_before};
use crate::{history, index, record};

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
    index::matching_seqs(db, query)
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
        .open_blob(&history::blob_key(id, Kind::of(&format)))
        .expect("open the blob")?;
    let mut bytes = Vec::new();
    blob.reader()
        .read_to_end(&mut bytes)
        .expect("read the blob");
    Some(bytes)
}

/// The indexes of the migration, listed apart from the gadget's own list.
pub const INDEXES: [&str; 2] = ["clipboard_words", "clipboard_fragments"];

/// A word in a script no other text of these tests has. FTS5 stores a term
/// without the beginning it shares with the term before it, so the bytes of
/// an ordinary word can be missing from an index that holds the word.
pub const MARKER: &str = "жщю";

/// Which of [`INDEXES`] hold the bytes of [`MARKER`].
pub fn indexes_holding_the_marker(db: &SqlHandle) -> Vec<&'static str> {
    INDEXES
        .into_iter()
        .filter(|index| {
            db.query(&format!("SELECT block FROM {index}_data"), &[])
                .expect("read the index")
                .iter()
                .filter_map(|row| row.blob(0))
                .any(|block| {
                    block
                        .windows(MARKER.len())
                        .any(|window| window == MARKER.as_bytes())
                })
        })
        .collect()
}

/// FTS5's own check of both indexes against the table they index.
pub fn assert_in_step(db: &SqlHandle) {
    for index in INDEXES {
        db.execute(
            &format!("INSERT INTO {index} ({index}, rank) VALUES ('integrity-check', 1)"),
            &[],
        )
        .unwrap_or_else(|error| panic!("{index} is out of step: {error}"));
    }
}

/// What `images::info` says of a picture of this size.
pub fn picture_info(width: u32, height: u32) -> Result<ImageInfo, ImageError> {
    let size = ImageSize { width, height };
    Ok(ImageInfo::new(ImageFormat::Png, size, false, 8, false))
}

/// The keys of every stored blob.
pub fn blob_keys(db: &SqlHandle) -> Vec<String> {
    db.blob_keys(None).expect("list the blobs")
}

pub fn injected() -> SqlError {
    SqlError::Other("injected".to_owned())
}

/// Runs `act` on a database `prepare` makes, failing its first statement,
/// then its second and so on until it succeeds, and calls `check` after each
/// failure.
pub fn fail_each_statement<S>(
    prepare: impl Fn() -> (SqlHandle, S),
    act: impl Fn(&SqlHandle, &S) -> Result<(), String>,
    check: impl Fn(&SqlHandle, &S),
) {
    for passes in 0.. {
        let (db, state) = prepare();
        Fakes::current().fail_sql_after(passes, injected());
        match act(&db, &state) {
            Ok(()) => {
                // Success means the failure waits for a statement that never
                // came. One that was swallowed leaves none waiting.
                db.query("SELECT 1", &[])
                    .expect_err("the change swallowed a failure");
                assert!(passes > 0, "no statement ran");
                return;
            }
            Err(error) => {
                assert!(error.ends_with("injected"), "statement {passes}: {error}");
                check(&db, &state);
            }
        }
    }
}

/// The whole storage time, part by part, as the gadget runs it.
pub fn delete_expired_in_parts(
    db: &SqlHandle,
    days: u64,
    now: i64,
    part: i64,
) -> Result<(), String> {
    let before = expired_before(days, now);
    while delete_part(db, before, part)? == part.unsigned_abs() {}
    Ok(())
}

pub fn delete_expired(db: &SqlHandle, days: u64, now: i64) -> Result<(), String> {
    delete_expired_in_parts(db, days, now, ENTRIES_PER_PART)
}
