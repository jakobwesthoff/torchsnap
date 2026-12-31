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
use torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES;
use torchsnap_storage::{
    GuestDatabase, GuestSqlError, SqlMemoryBound, SqlValue as HostSqlValue, StatementBounds,
    TransactionId, TransactionMode,
};

use super::super::GadgetState;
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

/// How long a statement may run when no call is running, which a guest
/// cannot reach.
pub(super) const NO_CALL_STATEMENT_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(60);

/// The deadline of a VACUUM that has no time limit, which only a hung disk
/// reaches.
const VACUUM_BACKSTOP: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

impl GadgetState {
    /// The limits of a statement of the running call: it ends when the call
    /// does.
    fn statement_bounds(&self) -> StatementBounds {
        let deadline = self
            .budget
            .deadline()
            .unwrap_or_else(|| std::time::Instant::now() + NO_CALL_STATEMENT_TIMEOUT);
        StatementBounds {
            deadline,
            max_result_bytes: MAX_SQL_RESULT_BYTES,
            abort: self.budget.abort_flag(),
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

    /// The error of a SQL call refused before it reached the database.
    fn refused(&self, call: &str, message: String) -> SqlError {
        self.log_cap_error("gadget.cap.sql", call, &message);
        SqlError::Other(torchsnap_gadget_sql::failure::cap_text(
            message,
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
            Err(e) => Err(self.refused(call, format!("resolve SQL handle: {e}"))),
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
            Err(e) => Err(self.refused(call, format!("resolve transaction: {e}"))),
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
            Ok(()) => Ok(Ok(())),
            Err(error) => self.sql_failure("rollback", error),
        }
    }

    fn drop(&mut self, transaction: Resource<TransactionEntry>) -> wasmtime::Result<()> {
        let rep = transaction.rep();
        self.transaction_reps.retain(|&held| held != rep);
        let entry = self.wasi_table.delete(transaction)?;
        self.roll_back_dropped(&entry);
        Ok(())
    }
}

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
#[path = "sql_tests.rs"]
mod tests;
