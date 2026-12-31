// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SQL host import
//
// The bridge opens the instance's connection to the gadget's
// database from the SQL cap in `enable()`, before the guest
// runs, and the migrations from the manifest's
// `[storage.sql] migrations = [...]` list run then.
// `sql::connection()` hands out lightweight handles backed
// by that instance's `Arc<GuestDatabase>`, whose statements
// run on a thread of their own. A statement that runs past
// the call's limit is given up and ends the call with a trap.
// A VACUUM has bounds of its own (`vacuum_bounds`).
// =========================================================

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use wasmtime::component::Resource;
use wasmtime::error::Context as _;

use crate::bindings;
use crate::bindings::torchsnap::host::sql_storage::{BatchError, BeginMode, SqlError};
use torchsnap_base::blob::ReadBounds;
use torchsnap_gadget_ui::limits::{MAX_SQL_RESULT_BYTES, MAX_SQL_VALUE_BYTES};
use torchsnap_storage::{
    BlobWriter, GuestDatabase, GuestSqlError, PutBlobError, ReadError, SqlMemoryBound,
    SqlValue as HostSqlValue, StatementBounds, TransactionId, TransactionMode,
};

use super::super::GadgetState;
use super::blobs::BlobEntry;
use crate::runtime::call_clock::Held;

/// Whether and how the gadget's SQL storage is configured.
/// Lives on the bridge across disable/re-enable cycles.
#[derive(Clone)]
pub enum SqlConfig {
    None,
    Configured {
        // Read back only by `WasmGadgetBridge` tests via
        // `sql_config_for_tests()`; the live connection is opened from
        // `SqlStorageCap` by each instance.
        #[allow(dead_code)]
        db_path: PathBuf,
        #[allow(dead_code)]
        migrations: Arc<Vec<String>>,
    },
}

/// A blob writer of the gadget in the wasmtime `ResourceTable`. It stands
/// for the writer in [`GadgetState`], which has at most one.
pub struct BlobWriterEntry;

/// The writer behind the open `blob-writer` of the gadget.
pub struct OpenBlobWriter {
    rep: u32,
    transaction: TransactionId,
    writer: BlobWriter,
}

/// Internal entry stored in the wasmtime `ResourceTable`.
pub struct SqlHandleEntry {
    storage: Arc<GuestDatabase>,
}

/// A transaction of the gadget in the wasmtime `ResourceTable`.
pub struct TransactionEntry {
    storage: Arc<GuestDatabase>,
    id: TransactionId,
}

impl bindings::torchsnap::host::sql_storage::Host for GadgetState {
    fn connection(
        &mut self,
    ) -> wasmtime::Result<
        Result<Resource<SqlHandleEntry>, bindings::torchsnap::host::sql_storage::SqlError>,
    > {
        // The interface gate admits the import only for a gadget with the
        // SQL cap, and the bridge opens the database before any guest
        // code runs, so only an instance built outside `enable()` lands
        // here without one. The gadget gets an error it can read, as for
        // any other call on a database it cannot use.
        let Some(storage) = self.sql_storage.as_ref() else {
            let error = SqlError::Other("the gadget's database is not open".to_owned());
            self.log_cap_error(
                "gadget.cap.sql",
                "connection",
                &"the gadget's database is not open",
            );
            return Ok(Err(error));
        };

        let entry = SqlHandleEntry {
            storage: Arc::clone(storage),
        };
        let handle = self.wasi_table.push(entry).context("open a SQL handle")?;

        self.sql_handle_reps.push(handle.rep());

        Ok(Ok(handle))
    }
}

/// The deadline of a VACUUM that has no time limit, which only a hung disk
/// reaches.
const VACUUM_BACKSTOP: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

impl GadgetState {
    /// The limits of a statement of the running call: it ends when the call
    /// does.
    fn statement_bounds(&self) -> StatementBounds {
        let ReadBounds { deadline, abort } = self.call_bounds();
        StatementBounds {
            deadline,
            max_result_bytes: MAX_SQL_RESULT_BYTES,
            max_value_bytes: MAX_SQL_VALUE_BYTES,
            abort,
        }
    }

    /// The limits of a VACUUM, which takes as long as the database is large:
    /// it has no time limit and holds the call's clock for as long as the
    /// returned hold lives. Something has to be able to end it, so a call
    /// nobody can turn off bounds it like any statement, and so does a
    /// teardown call, which may not be held.
    fn vacuum_bounds(&self) -> (StatementBounds, Option<Held>) {
        if let Some(abort) = self.budget.abort_flag()
            && let Some(held) = self.budget.hold(Instant::now())
        {
            let bounds = StatementBounds {
                deadline: Instant::now() + VACUUM_BACKSTOP,
                max_result_bytes: MAX_SQL_RESULT_BYTES,
                max_value_bytes: MAX_SQL_VALUE_BYTES,
                abort: Some(abort),
            };
            return (bounds, Some(held));
        }
        (self.statement_bounds(), None)
    }

    /// What a failed SQL call gives the guest. A statement that was given
    /// up ends the call with a trap, which `bound_hit` explains by the
    /// budget: the gadget is turned off as for any call past its limit. So
    /// does a statement that needed more memory than the gadget's
    /// connection may hold. Any other failure, a statement stopped at its
    /// deadline or by the turn-off included, reaches the gadget as a
    /// `sql-error` (cut to 4 KiB). The record of the call holds the text
    /// before that cut.
    fn sql_failure<T>(
        &mut self,
        call: &str,
        error: GuestSqlError,
    ) -> wasmtime::Result<Result<T, SqlError>> {
        let message = format!("{call}: {error}");
        self.log_cap_error("gadget.cap.sql", call, &message);
        match error {
            GuestSqlError::Abandoned { .. } => Err(wasmtime::Trap::Interrupt.into()),
            GuestSqlError::OutOfMemory { budget } => {
                Err(wasmtime::Error::new(SqlMemoryBound { budget }))
            }
            GuestSqlError::Failed(failure) => Ok(Err(typed(&failure, message))),
            GuestSqlError::Unusable => Ok(Err(SqlError::Other(
                torchsnap_gadget_sql::failure::cap_text(
                    message,
                    torchsnap_gadget_sql::failure::MAX_TEXT_BYTES,
                ),
            ))),
        }
    }

    /// Lets go of the transactions the guest still holds, which rolls back
    /// the open one. The instance's end calls it before it closes the
    /// connection, which the entries hold a reference to.
    pub(crate) fn drain_transactions(&mut self) {
        // The rollback removes what the writer wrote.
        self.blob_writer = None;
        for rep in std::mem::take(&mut self.transaction_reps) {
            let resource: Resource<TransactionEntry> = Resource::new_own(rep);
            let Ok(entry) = self.wasi_table.delete(resource) else {
                continue;
            };
            if self.roll_back_dropped(&entry) {
                torchsnap_base::record!(
                    self.console,
                    Warn,
                    "gadget.cap.sql";
                    "Rolled back the SQL transaction the gadget left open"
                );
            }
        }
    }

    /// Rolls back the transaction of `entry` if the gadget let go of it
    /// without ending it, and returns whether one was open. A gadget that
    /// leaves a scope with `?` drops its transaction, which is how it
    /// abandons one, so a rollback here is no failure. One that cannot be
    /// done is recorded.
    fn roll_back_dropped(&self, entry: &TransactionEntry) -> bool {
        match entry.storage.end_dropped(entry.id) {
            Ok(was_open) => was_open,
            Err(error) => {
                self.log_cap_error(
                    "gadget.cap.sql",
                    "transaction",
                    &format!("could not roll back a dropped transaction: {error}"),
                );
                false
            }
        }
    }

    /// Forgets the blob writer of `transaction`, which ended without a
    /// commit. The rollback removed what the writer wrote.
    fn forget_blob_writer_of(&mut self, transaction: TransactionId) {
        if self
            .blob_writer
            .as_ref()
            .is_some_and(|open| open.transaction == transaction)
        {
            self.blob_writer = None;
        }
    }

    /// The `invalid-statement` of a blob call that the gadget's own order of
    /// calls rules out. `reason` is the whole text the gadget reads.
    fn invalid(&self, call: &str, reason: &str) -> SqlError {
        self.log_cap_error("gadget.cap.sql", call, &reason);
        SqlError::InvalidStatement(reason.to_owned())
    }

    /// The `other` error of a call that cannot be carried out, such as one
    /// on an unknown handle or with content that is gone. `reason` is the
    /// whole text the gadget reads.
    fn refused(&self, call: &str, reason: &str) -> SqlError {
        self.log_cap_error("gadget.cap.sql", call, &reason);
        SqlError::Other(torchsnap_gadget_sql::failure::cap_text(
            reason.to_owned(),
            torchsnap_gadget_sql::failure::MAX_TEXT_BYTES,
        ))
    }

    /// The database behind `handle`, or the refusal of `call`.
    fn database(
        &self,
        handle: &Resource<SqlHandleEntry>,
        call: &str,
    ) -> Result<Arc<GuestDatabase>, SqlError> {
        match self.wasi_table.get(handle) {
            Ok(entry) => Ok(Arc::clone(&entry.storage)),
            Err(e) => Err(self.refused(call, &format!("resolve SQL handle: {e}"))),
        }
    }

    /// The database and id of `transaction`, or the refusal of `call`.
    fn transaction(
        &self,
        transaction: &Resource<TransactionEntry>,
        call: &str,
    ) -> Result<(Arc<GuestDatabase>, TransactionId), SqlError> {
        match self.wasi_table.get(transaction) {
            Ok(entry) => Ok((Arc::clone(&entry.storage), entry.id)),
            Err(e) => Err(self.refused(call, &format!("resolve transaction: {e}"))),
        }
    }
}

/// How the gadget reads a statement that failed: the case SQLite's code
/// and the host's own limits give it (`torchsnap_gadget_sql::failure`), with
/// the whole text `message`.
fn typed(failure: &anyhow::Error, message: String) -> SqlError {
    use torchsnap_gadget_sql::failure::{MAX_TEXT_BYTES, SqlFailure, cap_text, classify};
    let message = cap_text(message, MAX_TEXT_BYTES);
    // A result past the cap the host collects for a statement is a size
    // failure like a statement past its limits.
    if failure.chain().any(|cause| {
        cause
            .downcast_ref::<torchsnap_storage::RowTooLarge>()
            .is_some()
    }) {
        return SqlError::TooLarge(message);
    }
    match classify(failure.as_ref()) {
        SqlFailure::Full => SqlError::Full(message),
        SqlFailure::TooLarge => SqlError::TooLarge(message),
        SqlFailure::Busy => SqlError::Busy(message),
        SqlFailure::Constraint(_) => SqlError::Constraint(message),
        SqlFailure::InvalidStatement(_) => SqlError::InvalidStatement(message),
        SqlFailure::Other(_) => SqlError::Other(message),
    }
}

impl bindings::torchsnap::host::sql_storage::HostSqlHandle for GadgetState {
    fn execute(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        sql: String,
        params: Vec<bindings::torchsnap::host::sql_storage::SqlValue>,
    ) -> wasmtime::Result<Result<u64, SqlError>> {
        let storage = match self.database(&handle, "execute") {
            Ok(storage) => storage,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let native_params: Vec<HostSqlValue> = params.into_iter().map(Into::into).collect();
        let bounds = self.statement_bounds();
        let executed = storage.execute(sql, native_params, bounds);
        match executed {
            Ok(n) => Ok(Ok(n as u64)),
            Err(error) => self.sql_failure("execute", error),
        }
    }

    fn query(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        sql: String,
        params: Vec<bindings::torchsnap::host::sql_storage::SqlValue>,
    ) -> wasmtime::Result<
        Result<Vec<Vec<bindings::torchsnap::host::sql_storage::SqlValue>>, SqlError>,
    > {
        let storage = match self.database(&handle, "query") {
            Ok(storage) => storage,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let native_params: Vec<HostSqlValue> = params.into_iter().map(Into::into).collect();
        let bounds = self.statement_bounds();
        let queried = storage.query(sql, native_params, bounds);
        match queried {
            Ok(rows) => Ok(Ok(rows
                .into_iter()
                .map(|row| row.into_iter().map(Into::into).collect())
                .collect())),
            Err(error) => self.sql_failure("query", error),
        }
    }

    fn execute_batch(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        sql: String,
        rows: Vec<Vec<bindings::torchsnap::host::sql_storage::SqlValue>>,
    ) -> wasmtime::Result<Result<u64, BatchError>> {
        let storage = match self.database(&handle, "execute-batch") {
            Ok(storage) => storage,
            Err(error) => return Ok(Err(BatchError { row: None, error })),
        };
        let native_rows: Vec<Vec<HostSqlValue>> = rows
            .into_iter()
            .map(|row| row.into_iter().map(Into::into).collect())
            .collect();
        let bounds = self.statement_bounds();
        match storage.execute_batch(sql, native_rows, bounds) {
            Ok(changed) => Ok(Ok(changed as u64)),
            Err(failure) => {
                let row = failure.row.and_then(|row| u32::try_from(row).ok());
                Ok(self
                    .sql_failure::<u64>("execute-batch", failure.error)?
                    .map_err(|error| BatchError { row, error }))
            }
        }
    }

    fn begin(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        mode: BeginMode,
    ) -> wasmtime::Result<Result<Resource<TransactionEntry>, SqlError>> {
        let storage = match self.database(&handle, "begin") {
            Ok(storage) => storage,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let mode = match mode {
            BeginMode::Deferred => TransactionMode::Deferred,
            BeginMode::Immediate => TransactionMode::Immediate,
        };
        let id = match storage.begin(mode, self.statement_bounds()) {
            Ok(id) => id,
            Err(error) => return self.sql_failure("begin", error),
        };
        let entry = TransactionEntry { storage, id };
        // A full table ends the call, as for a handle. The transaction
        // the host began is then rolled back with the entry.
        let pushed = self.wasi_table.push(entry);
        let held = match pushed {
            Ok(held) => held,
            Err(error) => {
                if let Some(storage) = self.sql_storage.as_ref() {
                    self.roll_back_dropped(&TransactionEntry {
                        storage: Arc::clone(storage),
                        id,
                    });
                }
                return Err(error).context("open a transaction");
            }
        };
        self.transaction_reps.push(held.rep());
        Ok(Ok(held))
    }

    fn open_blob(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        key: String,
    ) -> wasmtime::Result<Result<Option<Resource<BlobEntry>>, SqlError>> {
        let storage = match self.database(&handle, "open-blob") {
            Ok(storage) => storage,
            Err(refusal) => return Ok(Err(refusal)),
        };
        match storage.open_blob(&key, &self.call_bounds()) {
            Ok(Some(blob)) => Ok(Ok(Some(self.hold_blob(blob)?))),
            Ok(None) => Ok(Ok(None)),
            Err(ReadError::Stopped) => Err(wasmtime::Trap::Interrupt.into()),
            Err(ReadError::Gone) => self.sql_failure("open-blob", GuestSqlError::Unusable),
            Err(ReadError::Failed(error)) => self.sql_failure("open-blob", error),
        }
    }

    fn blob_keys(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        after: Option<String>,
    ) -> wasmtime::Result<Result<Vec<String>, SqlError>> {
        let storage = match self.database(&handle, "blob-keys") {
            Ok(storage) => storage,
            Err(refusal) => return Ok(Err(refusal)),
        };
        match storage.blob_keys(after, self.statement_bounds()) {
            Ok(keys) => Ok(Ok(keys)),
            Err(error) => self.sql_failure("blob-keys", error),
        }
    }

    fn vacuum(
        &mut self,
        handle: Resource<SqlHandleEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let storage = match self.database(&handle, "vacuum") {
            Ok(storage) => storage,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let (bounds, _held) = self.vacuum_bounds();
        match storage.vacuum(bounds) {
            Ok(()) => Ok(Ok(())),
            Err(error) => self.sql_failure("vacuum", error),
        }
    }

    fn drop(&mut self, handle: Resource<SqlHandleEntry>) -> wasmtime::Result<()> {
        let rep = handle.rep();
        self.sql_handle_reps.retain(|&r| r != rep);
        self.wasi_table.delete(handle)?;
        Ok(())
    }
}

impl bindings::torchsnap::host::sql_storage::HostTransaction for GadgetState {
    fn commit(
        &mut self,
        transaction: Resource<TransactionEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let (storage, id) = match self.transaction(&transaction, "commit") {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if self
            .blob_writer
            .as_ref()
            .is_some_and(|open| open.transaction == id)
        {
            return Ok(Err(self.invalid(
                "commit",
                "commit: a blob writer is open: finish or drop it before the commit",
            )));
        }
        match storage.commit(id, self.statement_bounds()) {
            Ok(()) => Ok(Ok(())),
            Err(error) => self.sql_failure("commit", error),
        }
    }

    fn rollback(
        &mut self,
        transaction: Resource<TransactionEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let (storage, id) = match self.transaction(&transaction, "rollback") {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        match storage.rollback(id, self.statement_bounds()) {
            Ok(()) => {
                self.forget_blob_writer_of(id);
                Ok(Ok(()))
            }
            Err(error) => self.sql_failure("rollback", error),
        }
    }

    fn put_blob(
        &mut self,
        transaction: Resource<TransactionEntry>,
        key: String,
        content: Resource<BlobEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let content = self.blob(&content)?;
        let (storage, id) = match self.transaction(&transaction, "put-blob") {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        match storage.put_blob(id, &key, &*content, self.statement_bounds()) {
            Ok(()) => Ok(Ok(())),
            Err(PutBlobError::Source(error)) => {
                Ok(Err(self.refused("put-blob", &format!("put-blob: {error}"))))
            }
            Err(PutBlobError::Stopped) => Err(wasmtime::Trap::Interrupt.into()),
            Err(PutBlobError::Database(error)) => self.sql_failure("put-blob", error),
        }
    }

    fn create_blob(
        &mut self,
        transaction: Resource<TransactionEntry>,
        key: String,
    ) -> wasmtime::Result<Result<Resource<BlobWriterEntry>, SqlError>> {
        let (storage, id) = match self.transaction(&transaction, "create-blob") {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if self.blob_writer.is_some() {
            return Ok(Err(self.invalid(
                "create-blob",
                "create-blob: a blob writer is open already: finish or drop it first",
            )));
        }
        let writer = match storage.create_blob(id, &key, self.statement_bounds()) {
            Ok(writer) => writer,
            Err(error) => return self.sql_failure("create-blob", error),
        };
        let handle = self
            .wasi_table
            .push(BlobWriterEntry)
            .context("open a blob writer")?;
        self.blob_writer = Some(OpenBlobWriter {
            rep: handle.rep(),
            transaction: id,
            writer,
        });
        Ok(Ok(handle))
    }

    fn delete_blob(
        &mut self,
        transaction: Resource<TransactionEntry>,
        key: String,
    ) -> wasmtime::Result<Result<bool, SqlError>> {
        let (storage, id) = match self.transaction(&transaction, "delete-blob") {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        match storage.delete_blob(id, &key, self.statement_bounds()) {
            Ok(there) => Ok(Ok(there)),
            Err(error) => self.sql_failure("delete-blob", error),
        }
    }

    fn drop(&mut self, transaction: Resource<TransactionEntry>) -> wasmtime::Result<()> {
        let rep = transaction.rep();
        self.transaction_reps.retain(|&held| held != rep);
        let entry = self.wasi_table.delete(transaction)?;
        self.forget_blob_writer_of(entry.id);
        self.roll_back_dropped(&entry);
        Ok(())
    }
}

impl bindings::torchsnap::host::sql_storage::HostBlobWriter for GadgetState {
    fn append(
        &mut self,
        writer: Resource<BlobWriterEntry>,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let bounds = self.statement_bounds();
        let Some(open) = self
            .blob_writer
            .as_mut()
            .filter(|open| open.rep == writer.rep())
        else {
            return Ok(Err(
                self.invalid("append", &format!("append: {CLOSED_WRITER}"))
            ));
        };
        match open.writer.append(&bounds, &bytes) {
            Ok(()) => Ok(Ok(())),
            Err(error) => {
                // The blob is discarded and its key free.
                self.blob_writer = None;
                self.sql_failure("append", error)
            }
        }
    }

    fn finish(
        &mut self,
        writer: Resource<BlobWriterEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let bounds = self.statement_bounds();
        let Some(open) = self.blob_writer.take_if(|open| open.rep == writer.rep()) else {
            return Ok(Err(
                self.invalid("finish", &format!("finish: {CLOSED_WRITER}"))
            ));
        };
        match open.writer.finish(&bounds) {
            Ok(()) => Ok(Ok(())),
            Err(error) => self.sql_failure("finish", error),
        }
    }

    fn drop(&mut self, writer: Resource<BlobWriterEntry>) -> wasmtime::Result<()> {
        let bounds = self.statement_bounds();
        if let Some(open) = self.blob_writer.take_if(|open| open.rep == writer.rep())
            && let Err(error) = open.writer.discard(&bounds)
        {
            // A call that is out of time traps here. Any other failure is on
            // record and the drop goes on.
            match self.sql_failure::<()>("drop-blob-writer", error)? {
                Ok(()) | Err(_) => {}
            }
        }
        self.wasi_table.delete(writer)?;
        Ok(())
    }
}

/// Why a writer takes no more calls: it finished, a write failed or its
/// transaction was rolled back.
const CLOSED_WRITER: &str = "the blob writer is no longer open";

// ---------------------------------------------------------
// SqlValue ↔ host SqlValue
// ---------------------------------------------------------

impl From<bindings::torchsnap::host::sql_storage::SqlValue> for HostSqlValue {
    fn from(v: bindings::torchsnap::host::sql_storage::SqlValue) -> Self {
        use bindings::torchsnap::host::sql_storage::SqlValue as Wit;
        match v {
            Wit::Null => HostSqlValue::Null,
            Wit::Integer(i) => HostSqlValue::Integer(i),
            Wit::Real(f) => HostSqlValue::Real(f),
            Wit::Text(s) => HostSqlValue::Text(s),
            Wit::Blob(b) => HostSqlValue::Blob(b),
        }
    }
}

impl From<HostSqlValue> for bindings::torchsnap::host::sql_storage::SqlValue {
    fn from(v: HostSqlValue) -> Self {
        use bindings::torchsnap::host::sql_storage::SqlValue as Wit;
        match v {
            HostSqlValue::Null => Wit::Null,
            HostSqlValue::Integer(i) => Wit::Integer(i),
            HostSqlValue::Real(f) => Wit::Real(f),
            HostSqlValue::Text(s) => Wit::Text(s),
            HostSqlValue::Blob(b) => Wit::Blob(b),
            HostSqlValue::List(_) => {
                debug_assert!(
                    false,
                    "SqlValue::List should never appear in result rows or cross the WIT boundary",
                );
                Wit::Null
            }
        }
    }
}

#[cfg(test)]
#[path = "sql_blob_tests.rs"]
mod blob_tests;
#[cfg(test)]
#[path = "sql_tests.rs"]
mod tests;
