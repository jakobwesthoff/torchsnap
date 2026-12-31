// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The statements on the history's database, but for those of the full-text
//! search, which are in `index.rs`. The migration explains the tables and the
//! order of the entries.
//!
//! An entry and its blobs always change in the same transaction, so a
//! failure leaves neither a row without its content nor a blob without its
//! row.
//!
//! An error is a message that starts with what was being done.

use std::collections::HashMap;
use std::fmt::Display;

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::images::ImageFormat;
use torchsnap_gadget_sdk::sql_storage::{
    BeginMode, Row, SqlError, SqlHandle, SqlValue, Transaction,
};

use crate::describe::{Description, Kind, format_label};
use crate::index::{self, overwriting};

/// The most entries one call of [`delete_oldest`] deletes for the storage
/// time and for "Clear history", which keeps their blob keys within the
/// largest result a statement may have.
pub const ENTRIES_PER_PART: i64 = 1_000;

/// The `seq` of an entry that moves to the front.
const FRONT_SEQ: &str = "(SELECT MAX(seq) + 1 FROM clipboard_entries)";

/// Whether the entry `?1` stands behind another one. No row when the history
/// holds no such entry.
const IS_BEHIND: &str = "SELECT seq < (SELECT MAX(seq) FROM clipboard_entries)
     FROM clipboard_entries WHERE id = ?1";

/// The number of entries of each primary format.
const FORMAT_COUNTS: &str =
    "SELECT primary_format, COUNT(*) FROM clipboard_entries GROUP BY primary_format";

/// The entries [`delete_oldest`] picks: at most `?2` of those copied before
/// `?1`, the oldest first.
const OLDEST: &str = "SELECT id FROM clipboard_entries WHERE copied_at < ?1
     ORDER BY copied_at, seq LIMIT ?2";

/// An entry that is not stored yet.
pub struct NewEntry<'a> {
    pub id: &'a str,
    pub copied_at: i64,
    pub source_app: Option<&'a str>,
    pub description: &'a Description,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub copied_at: i64,
    pub primary_format: Kind,
    /// Each stored format with the size of its content.
    pub formats: Vec<(ClipFormat, u64)>,
}

/// What a row of the list shows of an entry. The list finds it again by its
/// `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedEntry {
    pub id: String,
    pub copied_at: i64,
    pub primary_format: Kind,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statistics {
    pub total_entries: u64,
    pub entries_by_format: HashMap<Kind, u64>,
    pub total_size_bytes: u64,
}

/// The name the database has for a kind of content, in its rows and in the
/// keys of its blobs.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "text",
        Kind::Files => "files",
        Kind::Html => "html",
        Kind::Rtf => "rtf",
        Kind::Image => "image",
    }
}

/// The kind with this name in the database, the reverse of [`kind_name`].
pub fn kind_from_name(name: &str) -> Option<Kind> {
    [Kind::Text, Kind::Files, Kind::Html, Kind::Rtf, Kind::Image]
        .into_iter()
        .find(|&kind| kind_name(kind) == name)
}

/// What starts the stored name of a picture format without a name of its own.
/// It keeps `Other("png")` apart from `Png`.
const OTHER_PICTURE: &str = "other:";

/// The name the database has for the format of a picture.
pub fn picture_name(format: &ImageFormat) -> String {
    match format {
        ImageFormat::Png => "png".to_owned(),
        ImageFormat::Jpeg => "jpeg".to_owned(),
        ImageFormat::Webp => "webp".to_owned(),
        ImageFormat::Gif => "gif".to_owned(),
        ImageFormat::Tiff => "tiff".to_owned(),
        ImageFormat::Bmp => "bmp".to_owned(),
        ImageFormat::Other(name) => format!("{OTHER_PICTURE}{name}"),
    }
}

/// The format with this name in the database, the reverse of [`picture_name`].
pub fn picture_from_name(name: &str) -> Option<ImageFormat> {
    if let Some(other) = name.strip_prefix(OTHER_PICTURE) {
        return Some(ImageFormat::Other(other.to_owned()));
    }
    [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Webp,
        ImageFormat::Gif,
        ImageFormat::Tiff,
        ImageFormat::Bmp,
    ]
    .into_iter()
    .find(|format| picture_name(format) == name)
}

pub fn blob_key(id: &str, kind: Kind) -> String {
    format!("{id}/{}", kind_name(kind))
}

/// The key of the preview of the picture of the entry `id`.
pub fn preview_key(id: &str) -> String {
    format!("{id}/preview")
}

/// The preview of the picture of the entry `id`, `None` without one.
pub fn stored_preview(db: &SqlHandle, id: &str) -> Result<Option<Blob>, String> {
    db.open_blob(&preview_key(id))
        .map_err(failed("open the preview of the picture"))
}

// =========================================================
// Storing and moving
// =========================================================

/// Moves the entry `id` to the front as a copy made now by `source_app`.
/// `false` when the history holds no such entry.
pub fn copied_again(
    db: &SqlHandle,
    id: &str,
    now: i64,
    source_app: Option<&str>,
) -> Result<bool, String> {
    move_to_front(
        db,
        "copied_at = ?2, source_app = ?3",
        &[
            SqlValue::from(id),
            SqlValue::from(now),
            optional(source_app),
        ],
        "look up an entry with the same content",
        "move the entry with the same content to the front",
    )
}

/// Moves the entry `id` to the front, as a paste does.
pub fn bring_to_front(db: &SqlHandle, id: &str, now: i64) -> Result<(), String> {
    const BUMP: &str = "bump the timestamp of the entry";

    move_to_front(
        db,
        "copied_at = ?2",
        &[SqlValue::from(id), SqlValue::from(now)],
        BUMP,
        BUMP,
    )
    .map(drop)
}

/// Sets the columns `set` of an entry and moves it to the front. `values`
/// starts with the entry's id, which is `?1`. `false` when the history holds
/// no such entry. `look_up` and `write` say in an error what was being done.
///
/// An entry that is at the front already keeps its `seq`. Nothing leaves the
/// indexes then, so they are not switched to overwriting.
fn move_to_front(
    db: &SqlHandle,
    set: &str,
    values: &[SqlValue],
    look_up: &str,
    write: &str,
) -> Result<bool, String> {
    let Some(found) = db
        .query_one(IS_BEHIND, &values[..1])
        .map_err(failed(look_up))?
    else {
        return Ok(false);
    };
    let written = if found.integer(0) == Some(1) {
        overwriting(db, |transaction| {
            transaction.execute(
                &format!("UPDATE clipboard_entries SET seq = {FRONT_SEQ}, {set} WHERE id = ?1"),
                values,
            )
        })
    } else {
        db.execute(
            &format!("UPDATE clipboard_entries SET {set} WHERE id = ?1"),
            values,
        )
    };
    written.map_err(failed(write))?;
    Ok(true)
}

/// Stores `entry` with its contents. In a full database the oldest entries
/// make room, and they stay when the new one does not fit after all.
pub fn insert(db: &SqlHandle, entry: &NewEntry, contents: &[ClipItem]) -> Result<(), String> {
    const ENTRY: &str = "insert the entry";
    let content_of = |format: &ClipFormat| {
        format!(
            "insert the content of the {} format",
            kind_name(Kind::of(format))
        )
    };

    let transaction = db.begin(BeginMode::Immediate).map_err(failed(ENTRY))?;

    // The blobs go in first. The host refuses a blob that would use the last
    // free part of the database, so the rows and the index still fit after.
    // That holds at the 4 GiB of the manifest. A much smaller bound would
    // need more room for the index than is kept free.
    for item in contents {
        let key = blob_key(entry.id, Kind::of(item.format()));
        put_blob_making_room(&transaction, &key, item.content())
            .map_err(failed(content_of(item.format())))?;
    }

    transaction
        .execute(
            "INSERT INTO clipboard_entries
                 (id, copied_at, primary_format, title, index_text, source_app)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            &[
                SqlValue::from(entry.id),
                SqlValue::from(entry.copied_at),
                SqlValue::from(kind_name(entry.description.primary_format)),
                SqlValue::from(entry.description.title.as_str()),
                SqlValue::from(entry.description.index_text.as_str()),
                optional(entry.source_app),
            ],
        )
        .map_err(failed(ENTRY))?;

    for item in contents {
        transaction
            .execute(
                "INSERT INTO clipboard_content (entry_id, format, image_format, size_bytes)
                 VALUES (?1, ?2, ?3, ?4)",
                &[
                    SqlValue::from(entry.id),
                    SqlValue::from(kind_name(Kind::of(item.format()))),
                    match item.format() {
                        ClipFormat::Image(format) => SqlValue::from(picture_name(format).as_str()),
                        _ => SqlValue::Null,
                    },
                    SqlValue::from(integer(item.content().size_bytes())),
                ],
            )
            .map_err(failed(content_of(item.format())))?;
    }

    transaction.commit().map_err(failed(ENTRY))
}

/// Stores `content` as the preview of the picture of the entry `id`, and
/// makes room for it like [`insert`]. `false` when the history holds no such
/// entry, also when making room would delete it: nothing changes then.
pub fn insert_preview(db: &SqlHandle, id: &str, content: &Blob) -> Result<bool, String> {
    const PREVIEW: &str = "insert the preview of the picture";

    let transaction = db.begin(BeginMode::Immediate).map_err(failed(PREVIEW))?;
    put_blob_making_room(&transaction, &preview_key(id), content).map_err(failed(PREVIEW))?;
    // Asked after the blob, as making room may delete this very entry.
    let held = transaction
        .query(
            "SELECT 1 FROM clipboard_content WHERE entry_id = ?1 AND format = 'image'",
            &[SqlValue::from(id)],
        )
        .map_err(failed(PREVIEW))?;
    if held.is_empty() {
        // Dropping the transaction rolls it back.
        return Ok(false);
    }
    transaction.commit().map_err(failed(PREVIEW))?;
    Ok(true)
}

/// Puts `content` into the blob `key`. In a full database the oldest entries
/// make room.
fn put_blob_making_room(
    transaction: &Transaction,
    key: &str,
    content: &Blob,
) -> Result<(), String> {
    while let Err(error) = transaction.put_blob(key, content) {
        if !matches!(error, SqlError::Full(_)) {
            return Err(error.to_string());
        }
        match delete_oldest(transaction, i64::MAX, 1) {
            Ok(0) => return Err(error.to_string()),
            Ok(_) => {}
            // On a full disk SQLite has rolled the transaction back, and the
            // host then refuses the delete. The first error names the cause.
            Err(refused) => {
                return Err(format!(
                    "{error}; {}",
                    failed("delete the oldest entry")(refused)
                ));
            }
        }
    }
    Ok(())
}

/// The content of one format of the entry `id`, `None` without it.
pub fn stored_content(db: &SqlHandle, id: &str, kind: Kind) -> Result<Option<Blob>, String> {
    db.open_blob(&blob_key(id, kind)).map_err(failed(format!(
        "open the content of the {} format",
        kind_name(kind)
    )))
}

/// Every stored format of the entry `id`, as it goes to the clipboard again.
pub fn stored_contents(db: &SqlHandle, id: &str) -> Result<Vec<ClipItem>, String> {
    let entry = entry(db, id)?.ok_or("the history no longer holds it")?;
    entry
        .formats
        .into_iter()
        .map(|(format, _)| {
            let kind = Kind::of(&format);
            let content = stored_content(db, id, kind)?
                .ok_or_else(|| format!("its {} content is gone", format_label(kind)))?;
            Ok(ClipItem::new(format, content))
        })
        .collect()
}

// =========================================================
// Deleting
// =========================================================

/// Deletes the entry `id` and overwrites it in the database file.
pub fn remove(db: &SqlHandle, id: &str) -> Result<(), String> {
    overwriting(db, |transaction| {
        delete_blobs(
            transaction,
            "SELECT entry_id, format FROM clipboard_content WHERE entry_id = ?1",
            &[SqlValue::from(id)],
        )?;
        transaction.execute(
            "DELETE FROM clipboard_entries WHERE id = ?1",
            &[SqlValue::from(id)],
        )
    })
    .map(drop)
    .map_err(failed("delete the clipboard entry"))
}

/// The time before which entries are past a storage time of `days`. Zero days
/// count as one, as they would delete the whole history.
pub fn expired_before(days: u64, now: i64) -> i64 {
    const SECONDS_PER_DAY: u64 = 86_400;
    let kept = integer(days.max(1).saturating_mul(SECONDS_PER_DAY));
    now.saturating_sub(kept)
}

/// Deletes at most `part` of the entries copied before `before`, the oldest
/// first, and returns how many it deleted. As many as `part` means that more
/// may be left.
///
/// The part has its own transaction, so it stays deleted when a later call
/// runs out of time.
pub fn delete_part(db: &SqlHandle, before: i64, part: i64) -> Result<u64, String> {
    db.transaction(|transaction| delete_oldest(transaction, before, part))
        .map_err(failed("delete the oldest entries"))
}

/// Notes in the database that every entry it holds has to go, also one whose
/// copy time lies ahead of the clock.
pub fn request_clear(db: &SqlHandle) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO clipboard_clear (id, before)
         SELECT 1, COALESCE(MAX(copied_at) + 1, 0) FROM clipboard_entries",
        &[],
    )
    .map(drop)
    .map_err(failed("store the request"))
}

/// The time before which entries go for a "Clear history" that is not done.
pub fn requested_clear(db: &SqlHandle) -> Result<Option<i64>, String> {
    let found = db
        .query_one("SELECT before FROM clipboard_clear", &[])
        .map_err(failed("read the request"))?;
    Ok(found.and_then(|row| row.integer(0)))
}

/// Takes the text of the deleted entries out of the file and ends the request.
/// The request goes last, so that a stop before it repeats all of this.
pub fn finish_clear(db: &SqlHandle) -> Result<(), String> {
    index::rebuild(db)?;
    vacuum(db)?;
    db.execute("DELETE FROM clipboard_clear", &[])
        .map(drop)
        .map_err(failed("delete the request"))
}

/// Deletes the blobs of the contents `select` returns as `(entry_id, format)`
/// rows.
fn delete_blobs(
    transaction: &Transaction,
    select: &str,
    params: &[SqlValue],
) -> Result<(), SqlError> {
    for row in transaction.query(select, params)? {
        let (id, kind) = (column_text(&row, 0), column_kind(&row, 1));
        transaction.delete_blob(&blob_key(&id, kind))?;
        // A preview has no row of its own.
        if kind == Kind::Image {
            transaction.delete_blob(&preview_key(&id))?;
        }
    }
    Ok(())
}

/// Deletes at most `limit` of the entries copied before `before`, the oldest
/// first, and returns how many went.
fn delete_oldest(transaction: &Transaction, before: i64, limit: i64) -> Result<u64, SqlError> {
    let params = [SqlValue::from(before), SqlValue::from(limit)];
    // The blobs go first: FTS5 writes a deletion as new entries, which in a
    // full database need the pages the blobs free.
    delete_blobs(
        transaction,
        &format!("SELECT entry_id, format FROM clipboard_content WHERE entry_id IN ({OLDEST})"),
        &params,
    )?;
    transaction.execute(
        &format!("DELETE FROM clipboard_entries WHERE id IN ({OLDEST})"),
        &params,
    )
}

// =========================================================
// Reading
// =========================================================

/// The id of the entry at the front, `None` in an empty history.
pub fn newest_id(db: &SqlHandle) -> Result<Option<String>, String> {
    let found = db
        .query_one(
            "SELECT id FROM clipboard_entries ORDER BY seq DESC LIMIT 1",
            &[],
        )
        .map_err(failed("look up the newest entry"))?;
    Ok(found.map(|row| column_text(&row, 0)))
}

pub fn entry(db: &SqlHandle, id: &str) -> Result<Option<Entry>, String> {
    let found = db
        .query_one(
            "SELECT copied_at, primary_format
             FROM clipboard_entries WHERE id = ?1",
            &[SqlValue::from(id)],
        )
        .map_err(failed("load the clipboard entry"))?;
    let Some(row) = found else {
        return Ok(None);
    };
    let formats = db
        .query(
            "SELECT format, image_format, size_bytes FROM clipboard_content WHERE entry_id = ?1",
            &[SqlValue::from(id)],
        )
        .map_err(failed("load the formats of the entry"))?
        .iter()
        .map(|row| (column_format(row, 0, 1), column_count(row, 2)))
        .collect();

    Ok(Some(Entry {
        id: id.to_owned(),
        copied_at: row.integer(0).unwrap_or_default(),
        primary_format: column_kind(&row, 1),
        formats,
    }))
}

/// The entries of `seqs` that still exist, by their `seq`.
pub fn list_entries(db: &SqlHandle, seqs: &[i64]) -> Result<HashMap<i64, ListedEntry>, String> {
    Ok(db
        .query(
            "SELECT seq, id, copied_at, primary_format, title
             FROM clipboard_entries WHERE seq IN (SELECT value FROM json_each(?1))",
            &[SqlValue::list(seqs.iter().copied())],
        )
        .map_err(failed("load the entries of the list"))?
        .iter()
        .map(|row| {
            let entry = ListedEntry {
                id: column_text(row, 1),
                copied_at: row.integer(2).unwrap_or_default(),
                primary_format: column_kind(row, 3),
                title: column_text(row, 4),
            };
            (row.integer(0).unwrap_or_default(), entry)
        })
        .collect())
}

pub fn statistics(db: &SqlHandle) -> Result<Statistics, String> {
    let entries_by_format: HashMap<Kind, u64> = db
        .query(FORMAT_COUNTS, &[])
        .map_err(failed("count the entries per format"))?
        .iter()
        .map(|row| (column_kind(row, 0), column_count(row, 1)))
        .collect();
    // Previews have no rows, so this is the size of what the user copied.
    let total_size_bytes = db
        .query_one(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM clipboard_content",
            &[],
        )
        .map_err(failed("sum the size of the content"))?
        .map_or(0, |row| column_count(&row, 0));

    Ok(Statistics {
        total_entries: entries_by_format.values().sum(),
        entries_by_format,
        total_size_bytes,
    })
}

// =========================================================
// Cleaning up the file
// =========================================================

/// Gives the room of deleted entries back to the disk.
pub fn vacuum(db: &SqlHandle) -> Result<(), String> {
    db.vacuum().map_err(failed("vacuum the database"))
}

// =========================================================
// Values
// =========================================================

pub fn failed<E: Display>(operation: impl Display) -> impl FnOnce(E) -> String {
    move |error| format!("{operation}: {error}")
}

/// A count or size as SQLite stores it. Past `i64::MAX` it stays there.
fn integer(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn optional(value: Option<&str>) -> SqlValue {
    value.map_or(SqlValue::Null, SqlValue::from)
}

/// The text in column `column`, which the schema declares `NOT NULL`.
fn column_text(row: &Row, column: usize) -> String {
    row.text(column).unwrap_or_default().to_owned()
}

/// A count or size in column `column`, which is never negative.
fn column_count(row: &Row, column: usize) -> u64 {
    row.integer(column).unwrap_or_default().unsigned_abs()
}

fn column_kind(row: &Row, column: usize) -> Kind {
    kind_from_name(&column_text(row, column)).expect("the schema's CHECK allows known names only")
}

/// The format of a content row, from the columns `format` and `image_format`.
fn column_format(row: &Row, format: usize, image_format: usize) -> ClipFormat {
    match column_kind(row, format) {
        Kind::Text => ClipFormat::Text,
        Kind::Files => ClipFormat::Files,
        Kind::Html => ClipFormat::Html,
        Kind::Rtf => ClipFormat::Rtf,
        Kind::Image => ClipFormat::Image(
            picture_from_name(&column_text(row, image_format))
                .expect("only `picture_name` writes the column"),
        ),
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
