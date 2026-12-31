// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's blobs, in its own database: content too large to travel
//! through the gadget, stored under a key in pieces the host reads and
//! writes one at a time.
//!
//! The tables are the host's. A gadget's SQL may not name them
//! (`policy.rs`), so every function here runs inside
//! [`crate::policy::with_private_tables`] on a gadget's connection, and
//! none of them touches the authorizer itself: a store of the host can use
//! them on its own connection.
//!
//! A blob is one row and its chunks of 1 MiB, the last one shorter, so an
//! offset gives its chunk by division. Its `size` stays NULL until the
//! writer finishes, and a trigger removes the chunks with the row, whatever
//! the gadget set `foreign_keys` to. The ids are random, so a handle of a
//! deleted blob never reads another blob's bytes.

use anyhow::Context as _;
use rusqlite::{Connection, OptionalExtension as _, ffi, params};
use torchsnap_gadget_ui::limits::MAX_BLOB_KEY_BYTES;

/// The length of every chunk of a blob but its last.
pub const CHUNK_BYTES: usize = 1024 * 1024;

/// What a write of a blob leaves free at least.
const RESERVE_BYTES: u64 = 1024 * 1024;

/// The start of every name the blob tables use, which a gadget's SQL may
/// not name (`policy.rs`).
pub(crate) const RESERVED_PREFIX: &str = "torchsnap_blob";

/// The trigger that removes a blob's chunks with its row.
pub(crate) const DELETE_TRIGGER: &str = "torchsnap_blob_deleted";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS main.torchsnap_blob (
  id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, size INTEGER);
CREATE TABLE IF NOT EXISTS main.torchsnap_blob_chunk (
  blob_id INTEGER NOT NULL, position INTEGER NOT NULL, data BLOB NOT NULL, UNIQUE (blob_id, position));
CREATE TRIGGER IF NOT EXISTS main.torchsnap_blob_deleted AFTER DELETE ON torchsnap_blob
  BEGIN DELETE FROM torchsnap_blob_chunk WHERE blob_id = OLD.id; END;
";

/// Creates the blob tables where they are missing, on a connection that may
/// still name them: before [`crate::restrict`].
pub fn create_tables(conn: &mut Connection) -> anyhow::Result<()> {
    let transaction = conn.transaction().context("begin the blob tables")?;
    transaction
        .execute_batch(SCHEMA)
        .context("create the blob tables")?;
    transaction.commit().context("commit the blob tables")
}

/// An error of this module's own that `failure::classify` reads as SQLite's
/// error of `code`.
fn refusal(code: std::ffi::c_int, why: &str) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(ffi::Error::new(code), Some(why.to_owned()))
}

/// Refuses a key that is empty or longer than [`MAX_BLOB_KEY_BYTES`].
fn check_key(key: &str) -> Result<(), rusqlite::Error> {
    if key.is_empty() || key.len() > MAX_BLOB_KEY_BYTES {
        return Err(refusal(
            ffi::SQLITE_ERROR,
            &format!("a blob's key has 1 to {MAX_BLOB_KEY_BYTES} bytes"),
        ));
    }
    Ok(())
}

/// A count SQLite answers, such as a pragma's number of pages.
fn count(conn: &Connection, sql: &str) -> anyhow::Result<u64> {
    let value: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .with_context(|| format!("read {sql}"))?;
    u64::try_from(value).with_context(|| format!("{sql} is negative"))
}

/// The bound on the pages of the database. A gadget's rules refuse this
/// pragma, so a caller reads it on its own and hands it to the writes.
pub fn max_pages(conn: &Connection) -> anyhow::Result<u64> {
    count(conn, "PRAGMA main.max_page_count")
}

/// Fails as a full database unless `bytes` more of a blob leave the reserve
/// free: 1 % of the bound and at least 1 MiB, so that a gadget can still
/// delete and try again. The check comes before SQLite would run out of
/// room, which could roll the gadget's transaction back.
pub fn check_room(conn: &Connection, max_pages: u64, bytes: u64) -> anyhow::Result<()> {
    let page_size = crate::size::page_size(conn, "main")?;
    let used = count(conn, "PRAGMA main.page_count")?;
    let unused = count(conn, "PRAGMA main.freelist_count")?;
    let free = max_pages.saturating_sub(used).saturating_add(unused);
    // A value that overflows its page gives 4 bytes of each to the chain.
    // The pages of the tables' trees come out of the reserve.
    let needed = bytes.div_ceil(page_size.saturating_sub(4).max(1));
    let reserve = max_pages
        .div_ceil(100)
        .max(RESERVE_BYTES.div_ceil(page_size.max(1)));
    if free < needed.saturating_add(reserve) {
        return Err(refusal(ffi::SQLITE_FULL, "the database has no room for the blob").into());
    }
    Ok(())
}

/// A finished blob of the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    pub id: i64,
    pub size: u64,
}

/// The blob stored under `key`, once its writer finished.
pub fn find(conn: &Connection, key: &str) -> anyhow::Result<Option<Stored>> {
    conn.query_row(
        "SELECT id, size FROM main.torchsnap_blob WHERE key = ?1 AND size IS NOT NULL",
        [key],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )
    .optional()
    .context("look the blob up")?
    .map(|(id, size)| {
        let size = u64::try_from(size).context("a blob's size is negative")?;
        Ok(Stored { id, size })
    })
    .transpose()
}

/// Up to `max_bytes` bytes of `blob` from `offset`: fewer only at its end,
/// none at or past it. `None` when the blob was deleted.
pub fn read(
    conn: &Connection,
    blob: &Stored,
    offset: u64,
    max_bytes: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    let exists = conn
        .prepare("SELECT 1 FROM main.torchsnap_blob WHERE id = ?1")
        .and_then(|mut statement| statement.exists([blob.id]))
        .context("look for the blob")?;
    if !exists {
        return Ok(None);
    }
    let end = blob.size.min(offset.saturating_add(max_bytes as u64));
    let mut bytes = Vec::with_capacity(usize::try_from(end.saturating_sub(offset))?);
    let mut at = offset;
    let mut chunk = conn
        .prepare("SELECT data FROM main.torchsnap_blob_chunk WHERE blob_id = ?1 AND position = ?2")
        .context("prepare the read of a chunk")?;
    while at < end {
        let position = at / CHUNK_BYTES as u64;
        let start = position * CHUNK_BYTES as u64;
        let from = (at - start) as usize;
        let to = (end - start).min(CHUNK_BYTES as u64) as usize;
        chunk
            .query_row(params![blob.id, i64::try_from(position)?], |row| {
                let data = row.get_ref(0)?.as_blob()?;
                // A short chunk leaves `bytes` short, which fails below.
                bytes.extend_from_slice(data.get(from..to).unwrap_or_default());
                Ok(())
            })
            .with_context(|| format!("read chunk {position} of the blob"))?;
        anyhow::ensure!(
            bytes.len() as u64 == start + to as u64 - offset,
            "chunk {position} of the blob is shorter than the blob's size says"
        );
        at = start + to as u64;
    }
    Ok(Some(bytes))
}

/// The most keys one `blob-keys` call answers.
pub const KEY_PAGE: usize = 1000;

/// The keys of the finished blobs that sort after `after`, in byte order, at
/// most `limit` of them.
pub fn keys(conn: &Connection, after: Option<&str>, limit: usize) -> anyhow::Result<Vec<String>> {
    let mut statement = conn
        .prepare(
            "SELECT key FROM main.torchsnap_blob WHERE key > ?1 AND size IS NOT NULL \
             ORDER BY key LIMIT ?2",
        )
        .context("prepare the list of blob keys")?;
    // A key has at least one byte, so every key sorts after the empty text.
    let keys = statement
        .query_map(params![after.unwrap_or(""), i64::try_from(limit)?], |row| {
            row.get(0)
        })
        .and_then(Iterator::collect)
        .context("list the blob keys")?;
    Ok(keys)
}

/// Deletes the blob under `key` with its chunks and tells whether there was
/// one.
pub fn delete(conn: &Connection, key: &str) -> anyhow::Result<bool> {
    let deleted = conn
        .execute("DELETE FROM main.torchsnap_blob WHERE key = ?1", [key])
        .context("delete the blob")?;
    Ok(deleted > 0)
}

/// Writes one blob, inside a transaction its caller holds and does not
/// rewind to a savepoint, which would take back what was written. It keeps
/// no connection, so that the calls of a gadget can take it from one job of
/// its database to the next.
pub struct Writer {
    id: i64,
    /// The position of the next chunk.
    next_position: i64,
    /// The bytes written so far, `pending` not counted.
    size: u64,
    /// The bytes of the chunk that is not full yet.
    pending: Vec<u8>,
    max_pages: u64,
    /// A write failed, so the chunks no longer hold what was appended.
    broken: bool,
}

impl Writer {
    /// Takes `key` for a new blob, which [`find`] does not see until
    /// [`Writer::finish`].
    pub fn create(conn: &Connection, max_pages: u64, key: &str) -> anyhow::Result<Self> {
        check_key(key)?;
        let id = conn
            .query_row(
                "INSERT INTO main.torchsnap_blob (id, key) VALUES (random(), ?1) RETURNING id",
                [key],
                |row| row.get(0),
            )
            .context("create the blob")?;
        Ok(Self {
            id,
            next_position: 0,
            size: 0,
            pending: Vec::new(),
            max_pages,
            broken: false,
        })
    }

    /// Adds `bytes` to the end of the blob and stores each chunk that fills
    /// up.
    pub fn append(&mut self, conn: &Connection, bytes: &[u8]) -> anyhow::Result<()> {
        self.check_usable()?;
        let mut rest = bytes;
        while !rest.is_empty() {
            let (now, later) = rest.split_at(rest.len().min(CHUNK_BYTES - self.pending.len()));
            self.pending.extend_from_slice(now);
            rest = later;
            if self.pending.len() == CHUNK_BYTES {
                self.store(conn).inspect_err(|_| self.broken = true)?;
            }
        }
        Ok(())
    }

    /// Stores the last chunk and makes the blob readable. A blob that cannot
    /// be finished is removed, as the writer is gone and the key would stay
    /// taken.
    pub fn finish(mut self, conn: &Connection) -> anyhow::Result<()> {
        let finished = self.complete(conn);
        if finished.is_err() {
            // The first failure tells why; a transaction that SQLite rolled
            // back holds nothing to remove.
            let _removed_as_far_as_possible = self.discard(conn);
        }
        finished
    }

    fn complete(&mut self, conn: &Connection) -> anyhow::Result<()> {
        self.check_usable()?;
        if !self.pending.is_empty() {
            self.store(conn)?;
        }
        let finished = conn
            .execute(
                "UPDATE main.torchsnap_blob SET size = ?2 WHERE id = ?1",
                params![self.id, i64::try_from(self.size)?],
            )
            .context("finish the blob")?;
        anyhow::ensure!(finished == 1, "the blob was deleted while it was written");
        Ok(())
    }

    /// Removes what was written.
    pub fn discard(self, conn: &Connection) -> anyhow::Result<()> {
        conn.execute("DELETE FROM main.torchsnap_blob WHERE id = ?1", [self.id])
            .context("discard the blob")?;
        Ok(())
    }

    fn check_usable(&self) -> anyhow::Result<()> {
        if self.broken {
            return Err(refusal(ffi::SQLITE_ERROR, "an earlier write of the blob failed").into());
        }
        Ok(())
    }

    fn store(&mut self, conn: &Connection) -> anyhow::Result<()> {
        check_room(conn, self.max_pages, self.pending.len() as u64)?;
        // The row may be gone, deleted by its key or rewound to a savepoint;
        // a chunk without a row would stay in the file for good.
        let stored = conn
            .prepare(
                "INSERT INTO main.torchsnap_blob_chunk (blob_id, position, data)
                 SELECT ?1, ?2, ?3 WHERE EXISTS
                   (SELECT 1 FROM main.torchsnap_blob WHERE id = ?1)",
            )
            .and_then(|mut statement| {
                statement.execute(params![self.id, self.next_position, self.pending])
            })
            .context("store a chunk of the blob")?;
        anyhow::ensure!(stored == 1, "the blob was deleted while it was written");
        self.next_position += 1;
        self.size += self.pending.len() as u64;
        self.pending.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
