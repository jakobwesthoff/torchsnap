// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The blobs of a gadget's database: the calls of
//! `torchsnap_gadget_sql::blob` as jobs of the worker, one for each chunk.
//!
//! Content moves a chunk at a time between the caller's thread and the
//! worker, so a source that reads from the same database gets its turn
//! between two writes, and a call that ran out of time stops there.
//!
//! Writes need the gadget's transaction and are refused like its statements
//! once SQLite rolled it back. Reads need none, and they wait with
//! [`GuestDatabase::read`], so they never cost the gadget its database. The
//! host reads too, to show a stored picture, so what refuses a gadget's read
//! after such a rollback is a call of its own
//! ([`GuestDatabase::refuse_rolled_back`]).

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use rusqlite::Connection;
use torchsnap_base::blob::{Blob, BlobError, ReadBounds};
use torchsnap_gadget_sql::blob as tables;
use torchsnap_gadget_sql::policy::with_private_tables;
use torchsnap_gadget_sql::size::as_host;

use super::bounds::{BoundsGuard, GuestStatement};
use super::{
    GuestDatabase, GuestSqlError, MAX_BLOB_ROW_BYTES, ReadError, StatementBounds, TransactionId,
    refusal,
};

/// Why [`GuestDatabase::put_blob`] stored nothing.
#[derive(Debug)]
pub enum PutBlobError {
    /// The content to store could not be read.
    Source(BlobError),
    /// The call ran out of time or the gadget was turned off. What was
    /// written stays in the transaction, which ends with the gadget's
    /// instance.
    Stopped,
    Database(GuestSqlError),
}

impl From<GuestSqlError> for PutBlobError {
    fn from(error: GuestSqlError) -> Self {
        Self::Database(error)
    }
}

impl From<&StatementBounds> for ReadBounds {
    fn from(bounds: &StatementBounds) -> Self {
        Self {
            deadline: bounds.deadline,
            abort: bounds.abort.clone(),
        }
    }
}

/// Runs `work` on the blob tables under the bounds of the running job.
fn on_tables<T>(
    conn: &mut Connection,
    bounds: &StatementBounds,
    guest: GuestStatement<'_>,
    work: impl FnOnce(&Connection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let mut guard = BoundsGuard::install(conn, bounds, guest)?;
    let worked = with_private_tables(&mut guard, work);
    guard.report(worked)
}

impl GuestDatabase {
    /// Refuses a gadget's read of a stored blob while SQLite's rollback of
    /// its transaction is not ended, as its statements are.
    pub fn refuse_rolled_back(&self) -> Result<(), GuestSqlError> {
        self.shared
            .refuse_rolled_back()
            .map_err(GuestSqlError::Failed)
    }

    /// The blob stored under `key`, `None` when there is none.
    pub fn open_blob(
        self: &Arc<Self>,
        key: &str,
        bounds: &ReadBounds,
    ) -> Result<Option<Arc<dyn Blob>>, ReadError> {
        let key = key.to_owned();
        let found = self.read(bounds, move |conn, bounds, guest| {
            on_tables(conn, bounds, guest, |conn| tables::find(conn, &key))
        })?;
        Ok(found.map(|stored| {
            Arc::new(StoredBlob {
                database: Arc::downgrade(self),
                stored,
            }) as Arc<dyn Blob>
        }))
    }

    /// One page of the keys of the stored blobs that sort after `after`
    /// ([`tables::keys`]). While SQLite's rollback of the gadget's
    /// transaction is not ended it is refused, as a query is: the list would
    /// miss what the transaction wrote.
    pub fn blob_keys(
        &self,
        after: Option<String>,
        bounds: StatementBounds,
    ) -> Result<Vec<String>, GuestSqlError> {
        let shared = Arc::clone(&self.shared);
        self.run(bounds, move |conn, bounds, guest| {
            shared.refuse_rolled_back()?;
            on_tables(conn, bounds, guest, |conn| {
                tables::keys(conn, after.as_deref(), tables::KEY_PAGE)
            })
        })
    }

    /// Stores `content` under `key` in the gadget's transaction, or nothing.
    pub fn put_blob(
        self: &Arc<Self>,
        transaction: TransactionId,
        key: &str,
        content: &dyn Blob,
        bounds: StatementBounds,
    ) -> Result<(), PutBlobError> {
        let size = content.size_bytes();
        let read_bounds = ReadBounds::from(&bounds);
        let mut writer = self.blob_writer(transaction, key, size, &bounds)?;
        let mut written = 0;
        while written < size {
            // A statement of one chunk is too short for SQLite to look at
            // the bounds.
            if bounds.ran_out() {
                return Err(PutBlobError::Stopped);
            }
            let piece = match content.read_at(written, tables::CHUNK_BYTES, &read_bounds) {
                // Asking again would not end.
                Ok(piece) if piece.is_empty() => Err(PutBlobError::Source(BlobError::Failed(
                    "the content ends before its size".to_owned(),
                ))),
                Ok(piece) => Ok(piece),
                Err(BlobError::Stopped) => Err(PutBlobError::Stopped),
                Err(error) => Err(PutBlobError::Source(error)),
            };
            let piece = match piece {
                Ok(piece) => piece,
                Err(failure) => {
                    torchsnap_base::best_effort::discard(
                        writer.discard(&bounds),
                        "the failure of the source tells why",
                    );
                    // Out of time, the blob may still be there, so the call
                    // has to end.
                    return Err(if bounds.ran_out() {
                        PutBlobError::Stopped
                    } else {
                        failure
                    });
                }
            };
            written += piece.len() as u64;
            writer.append(&bounds, &piece)?;
        }
        Ok(writer.finish(&bounds)?)
    }

    /// Takes `key` for a new blob of the gadget's transaction, which
    /// [`GuestDatabase::open_blob`] does not find until the writer finishes.
    pub fn create_blob(
        self: &Arc<Self>,
        transaction: TransactionId,
        key: &str,
        bounds: StatementBounds,
    ) -> Result<BlobWriter, GuestSqlError> {
        self.blob_writer(transaction, key, 0, &bounds)
    }

    /// Deletes the blob under `key` in the gadget's transaction and tells
    /// whether there was one.
    pub fn delete_blob(
        &self,
        transaction: TransactionId,
        key: &str,
        bounds: StatementBounds,
    ) -> Result<bool, GuestSqlError> {
        let key = key.to_owned();
        self.write(transaction, &bounds, move |conn, bounds, guest| {
            on_tables(conn, bounds, guest, |conn| tables::delete(conn, &key))
        })
    }

    /// [`GuestDatabase::create_blob`], which first fails as a full database
    /// when the `announced` bytes of the content have no room, or the
    /// database is in its reserve already.
    fn blob_writer(
        self: &Arc<Self>,
        transaction: TransactionId,
        key: &str,
        announced: u64,
        bounds: &StatementBounds,
    ) -> Result<BlobWriter, GuestSqlError> {
        let key = key.to_owned();
        let writer = self.write(transaction, bounds, move |conn, bounds, guest| {
            // The gadget's rules refuse the read of the bound.
            let max_pages = as_host(conn, tables::max_pages)?;
            on_tables(conn, bounds, guest, |conn| {
                tables::check_room(conn, max_pages, announced)?;
                tables::Writer::create(conn, max_pages, &key)
            })
        })?;
        Ok(BlobWriter {
            database: Arc::downgrade(self),
            transaction,
            unfinished: Some(writer),
        })
    }

    /// Runs `work`, which writes blobs, if `transaction` is still the one
    /// the gadget holds. It refuses once SQLite rolled that transaction
    /// back. The job may hold a value as large as a row with a full chunk.
    fn write<T: Send + 'static>(
        &self,
        transaction: TransactionId,
        bounds: &StatementBounds,
        work: impl FnOnce(&mut Connection, &StatementBounds, GuestStatement<'_>) -> anyhow::Result<T>
        + Send
        + 'static,
    ) -> Result<T, GuestSqlError> {
        let shared = Arc::clone(&self.shared);
        let bounds = StatementBounds {
            max_result_bytes: MAX_BLOB_ROW_BYTES,
            max_value_bytes: MAX_BLOB_ROW_BYTES,
            ..bounds.clone()
        };
        self.run(bounds, move |conn, bounds, guest| {
            if shared.transaction.load(Ordering::SeqCst) != transaction.0 {
                return Err(anyhow::Error::new(refusal("the transaction has ended")));
            }
            shared.refuse_rolled_back()?;
            work(conn, bounds, guest)
        })
    }
}

// =========================================================
// Writing a blob
// =========================================================

/// Writes one blob of the gadget's transaction.
///
/// Each call takes the bounds of the running one, as a transaction can
/// outlive the call that made the writer. A writer that is only dropped is
/// forgotten, and what it wrote goes with the rollback of its transaction.
pub struct BlobWriter {
    database: Weak<GuestDatabase>,
    transaction: TransactionId,
    /// `None` once a job that wrote to the blob failed.
    unfinished: Option<tables::Writer>,
}

impl BlobWriter {
    /// Adds `bytes` to the end of the blob. A blob that failed to take some
    /// is discarded, which frees its key. Out of time, it stays and the
    /// answer is [`GuestSqlError::Abandoned`], so that the call ends and its
    /// transaction takes the blob along.
    pub fn append(&mut self, bounds: &StatementBounds, bytes: &[u8]) -> Result<(), GuestSqlError> {
        let database = self.database.upgrade().ok_or(GuestSqlError::Unusable)?;
        for piece in bytes.chunks(tables::CHUNK_BYTES) {
            let piece = piece.to_vec();
            // The job gives the writer back only if it wrote the piece.
            let mut writer = self.unfinished.take().ok_or_else(discarded)?;
            let written = database.write(self.transaction, bounds, move |conn, bounds, guest| {
                on_tables(conn, bounds, guest, |conn| {
                    let appended = writer.append(conn, &piece);
                    match appended {
                        Ok(()) => Ok(writer),
                        Err(error) => {
                            // A call that is out of time discards nothing: the
                            // delete of a large blob would not end in time
                            // either.
                            if !bounds.ran_out() {
                                torchsnap_base::best_effort::discard(
                                    writer.discard(conn),
                                    "the failed write tells why",
                                );
                            }
                            Err(error)
                        }
                    }
                })
            });
            let written = written.map_err(|error| ending_if_out_of_time(error, bounds))?;
            self.unfinished = Some(written);
        }
        Ok(())
    }

    /// Makes the blob readable to whoever reads the transaction's writes.
    pub fn finish(self, bounds: &StatementBounds) -> Result<(), GuestSqlError> {
        let database = self.database.upgrade().ok_or(GuestSqlError::Unusable)?;
        let writer = self.unfinished.ok_or_else(discarded)?;
        database
            .write(self.transaction, bounds, move |conn, bounds, guest| {
                on_tables(conn, bounds, guest, |conn| writer.finish(conn))
            })
            .map_err(|error| ending_if_out_of_time(error, bounds))
    }

    /// Removes what was written. A call that is out of time removes nothing
    /// and gets [`GuestSqlError::Abandoned`]: it has to end, and its
    /// transaction takes the blob along.
    pub fn discard(self, bounds: &StatementBounds) -> Result<(), GuestSqlError> {
        let (Some(database), Some(writer)) = (self.database.upgrade(), self.unfinished) else {
            return Ok(());
        };
        if bounds.ran_out() {
            return Err(abandoned(bounds));
        }
        database.write(self.transaction, bounds, move |conn, bounds, guest| {
            on_tables(conn, bounds, guest, |conn| writer.discard(conn))
        })
    }
}

/// The answer of a call that is out of time and may have left a blob
/// unfinished. Its trap keeps the gadget from committing that blob. The
/// database stays usable.
fn abandoned(bounds: &StatementBounds) -> GuestSqlError {
    GuestSqlError::Abandoned {
        turned_off: bounds
            .abort
            .as_ref()
            .is_some_and(|abort| abort.load(Ordering::SeqCst)),
    }
}

/// `error` of a write to a blob, as [`abandoned`] when the write failed and
/// its call is out of time.
fn ending_if_out_of_time(error: GuestSqlError, bounds: &StatementBounds) -> GuestSqlError {
    match error {
        GuestSqlError::Failed(_) if bounds.ran_out() => abandoned(bounds),
        other => other,
    }
}

/// The refusal of a writer whose blob a failed write took.
fn discarded() -> GuestSqlError {
    GuestSqlError::Failed(anyhow::Error::new(refusal(
        "an earlier write of the blob failed",
    )))
}

// =========================================================
// Reading a blob
// =========================================================

/// A blob of a gadget's database. It keeps no database open: once the
/// database closed, its content is gone.
struct StoredBlob {
    database: Weak<GuestDatabase>,
    stored: tables::Stored,
}

impl Blob for StoredBlob {
    fn size_bytes(&self) -> u64 {
        self.stored.size
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(
        &self,
        offset: u64,
        max_bytes: usize,
        bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError> {
        let database = self.database.upgrade().ok_or(BlobError::Gone)?;
        let stored = self.stored;
        let answer = database.read(bounds, move |conn, bounds, guest| {
            on_tables(conn, bounds, guest, |conn| {
                tables::read(conn, &stored, offset, max_bytes)
            })
        });
        match answer {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) | Err(ReadError::Gone) => Err(BlobError::Gone),
            Err(ReadError::Stopped) => Err(BlobError::Stopped),
            Err(ReadError::Failed(error)) => Err(BlobError::Failed(error.to_string())),
        }
    }
}

#[cfg(test)]
mod tests;
