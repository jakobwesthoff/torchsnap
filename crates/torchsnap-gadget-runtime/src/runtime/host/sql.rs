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
// =========================================================

use std::path::PathBuf;
use std::sync::Arc;

use wasmtime::component::Resource;
use wasmtime::error::Context as _;

use crate::bindings;
use crate::bindings::torchsnap::host::sql_storage::SqlError;
use torchsnap_storage::{
    GuestDatabase, GuestSqlError, SqlMemoryBound, SqlValue as HostSqlValue, StatementBounds,
};

use super::super::GadgetState;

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

/// The most one query may collect, and the longest value a statement may
/// build, on behalf of a gadget.
pub(crate) const MAX_RESULT_BYTES: usize = torchsnap_gadget_ui::limits::SQL_RESULT_BYTES;

/// How long a statement may run when no call is running, which a guest
/// cannot reach.
const NO_CALL_STATEMENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// How long the host's look at what a statement is may take: a query of the
/// schema, which runs in microseconds.
const CHECK_STATEMENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// What a statement says that SQLite stopped at its deadline.
const DEADLINE_TEXT: &str = "ran past the call's time limit";

/// The limits of one statement, whether its deadline is the call's ceiling
/// rather than the guest time the call has left, and whether it is an FTS5
/// rebuild that runs on the time the call has for rebuilds.
#[derive(Clone)]
struct CallStatement {
    bounds: StatementBounds,
    ends_at_ceiling: bool,
    rebuild: bool,
}

impl GadgetState {
    /// The limits of a statement of the running call. SQL runs on the
    /// host's CPU for the guest, so a statement may use the guest time the
    /// call has left, and never more than the ceiling has left.
    fn statement_bounds(&self) -> CallStatement {
        let now = std::time::Instant::now();
        let ceiling_left = self.budget.remaining_ceiling(now);
        let guest_left = self.budget.guest_time_left(now);
        let (left, ends_at_ceiling) = match (ceiling_left, guest_left) {
            (Some(ceiling), Some(guest)) => (ceiling.min(guest), ceiling < guest),
            _ => (NO_CALL_STATEMENT_TIMEOUT, false),
        };
        CallStatement {
            bounds: StatementBounds {
                deadline: now + left,
                max_result_bytes: MAX_RESULT_BYTES,
                abort: self.budget.abort_flag(),
            },
            ends_at_ceiling,
            rebuild: false,
        }
    }

    /// The limits of `sql`: an FTS5 rebuild runs on the time the call has
    /// for rebuilds (`rebuild_statement`), any other statement under
    /// `ordinary`. A call with no rebuild time left asks nothing of the
    /// database, so an ordinary statement pays for no look at it.
    fn statement_for(
        &self,
        storage: &GuestDatabase,
        sql: &str,
        ordinary: CallStatement,
    ) -> Result<CallStatement, GuestSqlError> {
        if self.budget.rebuild_time_left().is_zero() {
            return Ok(ordinary);
        }
        let check = StatementBounds {
            deadline: std::time::Instant::now() + CHECK_STATEMENT_TIMEOUT,
            max_result_bytes: MAX_RESULT_BYTES,
            abort: self.budget.abort_flag(),
        };
        if storage.is_an_fts5_rebuild(sql, check)? {
            Ok(self.rebuild_statement(ordinary))
        } else {
            Ok(ordinary)
        }
    }

    /// An FTS5 rebuild may run for the time the call has left for rebuilds,
    /// or, when that is less, for what any statement of the call may use.
    fn rebuild_statement(&self, ordinary: CallStatement) -> CallStatement {
        let own = std::time::Instant::now() + self.budget.rebuild_time_left();
        if own <= ordinary.bounds.deadline {
            return ordinary;
        }
        CallStatement {
            bounds: StatementBounds {
                deadline: own,
                ..ordinary.bounds
            },
            ends_at_ceiling: false,
            rebuild: true,
        }
    }

    /// Takes the running time of `statement`, begun at `started`, from the
    /// call's time for rebuilds when it was a rebuild.
    fn statement_ended(&mut self, statement: &CallStatement, started: std::time::Instant) {
        if statement.rebuild {
            self.budget.rebuild_ran(started.elapsed());
        }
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
        statement: &CallStatement,
        error: GuestSqlError,
    ) -> wasmtime::Result<Result<T, SqlError>> {
        let mut message = format!("{call}: {error}");
        if statement.rebuild
            && self.budget.rebuild_time_left().is_zero()
            && matches!(&error, GuestSqlError::Failed(failed) if format!("{failed:#}").contains(DEADLINE_TEXT))
        {
            message = format!(
                "{call}: the FTS5 rebuild used up the {} a call has for rebuilds",
                super::super::instance::describe_duration(self.budget.rebuild_total())
            );
        }
        self.log_cap_error("gadget.cap.sql", call, &message);
        match error {
            GuestSqlError::Abandoned { turned_off } => {
                if !turned_off && statement.ends_at_ceiling {
                    self.budget.mark_ceiling_reached();
                } else if !turned_off && statement.rebuild {
                    self.budget.mark_rebuild_ran_out();
                }
                Err(wasmtime::Trap::Interrupt.into())
            }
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

    /// The error of a SQL call refused before it reached the database.
    fn refused(&self, call: &str, message: String) -> SqlError {
        self.log_cap_error("gadget.cap.sql", call, &message);
        SqlError::Other(torchsnap_gadget_sql::failure::cap_text(
            message,
            torchsnap_gadget_sql::failure::MAX_TEXT_BYTES,
        ))
    }
}

/// How the gadget reads a statement that failed: the case SQLite's code
/// and the host's own limits give it (`torchsnap_gadget_sql::failure`), with
/// the whole text `message` where the case carries one.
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
        return SqlError::TooLarge;
    }
    match classify(failure.as_ref()) {
        SqlFailure::Full => SqlError::Full,
        SqlFailure::TooLarge => SqlError::TooLarge,
        SqlFailure::Busy => SqlError::Busy,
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
        let storage = match self.wasi_table.get(&handle) {
            Ok(entry) => Arc::clone(&entry.storage),
            Err(e) => {
                return Ok(Err(
                    self.refused("execute", format!("resolve SQL handle: {e}"))
                ));
            }
        };
        let native_params: Vec<HostSqlValue> = params.into_iter().map(Into::into).collect();
        let ordinary = self.statement_bounds();
        let statement = match self.statement_for(&storage, &sql, ordinary.clone()) {
            Ok(statement) => statement,
            Err(error) => return self.sql_failure("execute", &ordinary, error),
        };
        let started = std::time::Instant::now();
        let executed = storage.execute(sql, native_params, statement.bounds.clone());
        self.statement_ended(&statement, started);
        match executed {
            Ok(n) => Ok(Ok(n as u64)),
            Err(error) => self.sql_failure("execute", &statement, error),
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
        let storage = match self.wasi_table.get(&handle) {
            Ok(entry) => Arc::clone(&entry.storage),
            Err(e) => {
                return Ok(Err(
                    self.refused("query", format!("resolve SQL handle: {e}"))
                ));
            }
        };
        let native_params: Vec<HostSqlValue> = params.into_iter().map(Into::into).collect();
        let ordinary = self.statement_bounds();
        let statement = match self.statement_for(&storage, &sql, ordinary.clone()) {
            Ok(statement) => statement,
            Err(error) => return self.sql_failure("query", &ordinary, error),
        };
        let started = std::time::Instant::now();
        let queried = storage.query(sql, native_params, statement.bounds.clone());
        self.statement_ended(&statement, started);
        match queried {
            Ok(rows) => Ok(Ok(rows
                .into_iter()
                .map(|row| row.into_iter().map(Into::into).collect())
                .collect())),
            Err(error) => self.sql_failure("query", &statement, error),
        }
    }

    fn vacuum(
        &mut self,
        handle: Resource<SqlHandleEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let storage = match self.wasi_table.get(&handle) {
            Ok(entry) => Arc::clone(&entry.storage),
            Err(e) => {
                return Ok(Err(
                    self.refused("vacuum", format!("resolve SQL handle: {e}"))
                ));
            }
        };
        let statement = self.statement_bounds();
        match storage.vacuum(statement.bounds.clone()) {
            Ok(()) => Ok(Ok(())),
            Err(error) => self.sql_failure("vacuum", &statement, error),
        }
    }

    fn drop(&mut self, handle: Resource<SqlHandleEntry>) -> wasmtime::Result<()> {
        let rep = handle.rep();
        self.sql_handle_reps.retain(|&r| r != rep);
        self.wasi_table.delete(handle)?;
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
