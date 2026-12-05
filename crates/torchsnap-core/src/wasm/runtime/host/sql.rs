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

use crate::storage::{
    GuestDatabase, GuestSqlError, SqlMemoryBound, SqlValue as HostSqlValue, StatementBounds,
};
use crate::wasm::bindings;
use crate::wasm::bindings::torchsnap::host::sql_storage::SqlError;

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
const NO_CALL_STATEMENT: std::time::Duration = std::time::Duration::from_secs(60);

/// How long the host's look at what a statement is may take: a query of the
/// schema, which runs in microseconds.
const CHECK_STATEMENT: std::time::Duration = std::time::Duration::from_secs(2);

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
            _ => (NO_CALL_STATEMENT, false),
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
            deadline: std::time::Instant::now() + CHECK_STATEMENT,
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
            .downcast_ref::<crate::storage::RowTooLarge>()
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
mod tests {
    use super::*;
    use bindings::torchsnap::host::sql_storage::{Host, HostSqlHandle, SqlError, SqlValue as Wit};

    /// A gadget state whose only capability is SQL storage, the
    /// one capability these host imports read.
    fn state_with_sql_storage(storage: Arc<GuestDatabase>) -> GadgetState {
        GadgetState {
            sql_storage: Some(storage),
            ..GadgetState::default_for_test()
        }
    }

    /// A handle of `state`, which has a database.
    fn open_handle(state: &mut GadgetState) -> Resource<SqlHandleEntry> {
        state
            .connection()
            .expect("the call does not trap")
            .expect("the database is open")
    }

    /// What a gadget reads in `error`: the text it carries, or the case.
    fn text_of(error: SqlError) -> String {
        match error {
            SqlError::Full => "full".into(),
            SqlError::TooLarge => "too-large".into(),
            SqlError::Busy => "busy".into(),
            SqlError::Constraint(text)
            | SqlError::InvalidStatement(text)
            | SqlError::Other(text) => text,
        }
    }

    #[test]
    fn a_connection_without_storage_is_an_error_not_a_trap() {
        let mut state = GadgetState::default_for_test();

        let error = state
            .connection()
            .expect("a missing database is an error of the call, not a trap")
            .map(|_| ())
            .expect_err("no database was opened");

        assert!(
            matches!(&error, SqlError::Other(text) if text == "the gadget's database is not open"),
            "{error:?}"
        );
        assert!(state.sql_handle_reps.is_empty(), "no handle was pushed");
    }

    fn items_storage(dir: &tempfile::TempDir) -> Arc<GuestDatabase> {
        Arc::new(
            GuestDatabase::open(
                &dir.path().join("storage.sqlite3"),
                vec!["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);".into()],
                StatementBounds {
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
                    max_result_bytes: MAX_RESULT_BYTES,
                    abort: None,
                },
                Arc::default(),
                crate::storage::DatabaseLimits::GADGET,
            )
            .expect("open database"),
        )
    }

    /// The SQL imports for tests whose statements end within their limits:
    /// the outer `Result` is a trap, which they do not expect.
    trait Untrapped {
        fn execute_ok(
            &mut self,
            handle: Resource<SqlHandleEntry>,
            sql: String,
            params: Vec<Wit>,
        ) -> Result<u64, String>;
        fn query_ok(
            &mut self,
            handle: Resource<SqlHandleEntry>,
            sql: String,
            params: Vec<Wit>,
        ) -> Result<Vec<Vec<Wit>>, String>;
    }

    impl Untrapped for GadgetState {
        fn execute_ok(
            &mut self,
            handle: Resource<SqlHandleEntry>,
            sql: String,
            params: Vec<Wit>,
        ) -> Result<u64, String> {
            HostSqlHandle::execute(self, handle, sql, params)
                .expect("the call does not trap")
                .map_err(text_of)
        }

        fn query_ok(
            &mut self,
            handle: Resource<SqlHandleEntry>,
            sql: String,
            params: Vec<Wit>,
        ) -> Result<Vec<Vec<Wit>>, String> {
            HostSqlHandle::query(self, handle, sql, params)
                .expect("the call does not trap")
                .map_err(text_of)
        }
    }

    /// `Resource` is consumed by every call, so tests keep the rep
    /// and hand each call a borrow of the same table entry.
    fn handle(rep: u32) -> Resource<SqlHandleEntry> {
        Resource::new_borrow(rep)
    }

    fn insert(state: &mut GadgetState, rep: u32, name: &str) {
        state
            .execute_ok(
                handle(rep),
                "INSERT INTO items (name) VALUES (?)".to_string(),
                vec![Wit::Text(name.to_string())],
            )
            .expect("insert");
    }

    fn names(state: &mut GadgetState, rep: u32) -> Vec<String> {
        state
            .query_ok(
                handle(rep),
                "SELECT name FROM items ORDER BY name".to_string(),
                vec![],
            )
            .expect("query")
            .into_iter()
            .map(|row| match row.as_slice() {
                [Wit::Text(name)] => name.clone(),
                other => panic!("unexpected row {other:?}"),
            })
            .collect()
    }

    /// The failure of `sql` as the gadget reads it, from a call that
    /// does not trap.
    fn failure_of(state: &mut GadgetState, rep: u32, sql: &str) -> SqlError {
        HostSqlHandle::execute(state, handle(rep), sql.to_owned(), vec![])
            .expect("the call does not trap")
            .expect_err("the statement fails")
    }

    #[test]
    fn a_full_database_fails_as_full() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let limits = crate::storage::DatabaseLimits {
            max_bytes: 64 * 1024,
            ..crate::storage::DatabaseLimits::GADGET
        };
        let storage = Arc::new(
            GuestDatabase::open(
                &dir.path().join("storage.sqlite3"),
                vec!["CREATE TABLE blobs (b BLOB);".into()],
                StatementBounds {
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
                    max_result_bytes: MAX_RESULT_BYTES,
                    abort: None,
                },
                Arc::default(),
                limits,
            )
            .expect("open database"),
        );
        let mut state = state_with_sql_storage(storage);
        let rep = open_handle(&mut state).rep();

        // The first inserts fit; the file reaches its bound within 64.
        let full = (0..64).find_map(|_| {
            HostSqlHandle::execute(
                &mut state,
                handle(rep),
                "INSERT INTO blobs VALUES (zeroblob(16384))".to_owned(),
                vec![],
            )
            .expect("the call does not trap")
            .err()
        });

        assert!(matches!(full, Some(SqlError::Full)), "{full:?}");
    }

    #[test]
    fn a_constraint_failure_names_the_constraint() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();

        let error = failure_of(&mut state, rep, "INSERT INTO items (name) VALUES (NULL)");

        let SqlError::Constraint(text) = error else {
            panic!("a constraint failure, got {error:?}");
        };
        assert!(
            text.contains("NOT NULL constraint failed: items.name"),
            "{text}"
        );
    }

    #[test]
    fn a_statement_over_the_instruction_cap_is_too_large() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        let rows = vec!["('x')"; 9_000].join(",");

        let error = failure_of(
            &mut state,
            rep,
            &format!("INSERT INTO items (name) VALUES {rows}"),
        );

        assert!(matches!(error, SqlError::TooLarge), "{error:?}");
    }

    #[test]
    fn the_text_of_a_failure_is_cut_to_four_kib() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        // SQLite quotes the statement in its message, and 900 KiB fit the
        // statement limit.
        let statement = format!("SELEC {}", " ".repeat(900 * 1024));

        let error = failure_of(&mut state, rep, &statement);

        let SqlError::InvalidStatement(text) = error else {
            panic!("an invalid statement, got {error:?}");
        };
        assert!(text.len() <= 4096, "{} bytes", text.len());
        assert!(text.starts_with("execute: "), "{text}");
    }

    #[test]
    fn a_statement_that_does_not_parse_or_is_refused_is_an_invalid_statement() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();

        for sql in [
            "SELEC 1",
            "SELECT 1; SELECT 2",
            "SELECT * FROM nothing_here",
        ] {
            let error = failure_of(&mut state, rep, sql);
            assert!(
                matches!(error, SqlError::InvalidStatement(_)),
                "{sql}: {error:?}"
            );
        }
        let denied = failure_of(&mut state, rep, &attach_sql(&dir));
        assert!(
            matches!(denied, SqlError::InvalidStatement(_)),
            "{denied:?}"
        );
    }

    #[test]
    fn a_gadgets_vacuum_runs_and_inside_a_transaction_gets_sqlites_text() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        insert(&mut state, rep, "kept");

        HostSqlHandle::vacuum(&mut state, handle(rep))
            .expect("the call does not trap")
            .expect("the VACUUM runs");
        state
            .execute_ok(handle(rep), "BEGIN".to_string(), vec![])
            .expect("begin");
        let refused = HostSqlHandle::vacuum(&mut state, handle(rep))
            .expect("the call does not trap")
            .map_err(text_of)
            .expect_err("a transaction is open");

        assert!(
            refused.contains("cannot VACUUM from within a transaction"),
            "{refused}"
        );
        state
            .execute_ok(handle(rep), "ROLLBACK".to_string(), vec![])
            .expect("roll back");
        assert_eq!(names(&mut state, rep), ["kept"]);
    }

    fn attach_sql(dir: &tempfile::TempDir) -> String {
        format!(
            "ATTACH DATABASE '{}' AS other",
            dir.path().join("other.sqlite3").display()
        )
    }

    #[test]
    fn a_statement_of_a_call_that_is_turned_off_is_stopped() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_secs(2),
            std::time::Duration::from_secs(2),
        );
        state.budget.abort_handle().set();

        let err = state
            .query_ok(
                handle(rep),
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) \
                 SELECT count(*) FROM c"
                    .to_string(),
                vec![],
            )
            .expect_err("the abort was given before the statement");

        assert!(err.contains("turned off"), "unexpected error: {err}");
    }

    #[test]
    fn a_full_resource_table_refuses_the_next_handle_with_a_reason() {
        let dir = tempfile::tempdir().expect("open dir");
        let mut state = state_with_sql_storage(items_storage(&dir));

        let refused = (0..2_000_000)
            .find_map(|_| state.connection().err())
            .expect("the table has a limit, so some call must refuse");

        assert_eq!(
            format!("{refused:#}"),
            "open a SQL handle: resource table has no free keys"
        );
    }

    #[test]
    fn a_gadget_attach_returns_an_error_and_the_handle_keeps_working() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();

        let err = state
            .execute_ok(handle(rep), attach_sql(&dir), vec![])
            .expect_err("SQLite runs the ATTACH");
        assert!(err.contains("not authorized"), "unexpected error: {err}");
        assert!(!dir.path().join("other.sqlite3").exists());

        insert(&mut state, rep, "after");
        assert_eq!(names(&mut state, rep), vec!["after"]);
    }

    #[test]
    fn a_gadget_query_that_attaches_returns_an_error() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();

        let err = state
            .query_ok(handle(rep), attach_sql(&dir), vec![])
            .expect_err("SQLite runs the ATTACH");
        assert!(err.contains("not authorized"), "unexpected error: {err}");
        assert!(!dir.path().join("other.sqlite3").exists());
    }

    #[test]
    fn a_gadget_transaction_survives_a_denied_statement() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();

        state
            .execute_ok(handle(rep), "BEGIN".to_string(), vec![])
            .expect("begin");
        insert(&mut state, rep, "before");
        state
            .execute_ok(handle(rep), attach_sql(&dir), vec![])
            .expect_err("SQLite runs the ATTACH");
        insert(&mut state, rep, "after");
        state
            .execute_ok(handle(rep), "COMMIT".to_string(), vec![])
            .expect("commit");

        assert_eq!(names(&mut state, rep), vec!["after", "before"]);
    }
    #[test]
    fn a_denied_statement_is_recorded_with_the_text_the_gadget_gets() {
        use super::super::test_support::{OP, failures};

        let dir = tempfile::tempdir().expect("create temp dir");
        let collector = crate::console::Collector::new(true);
        let mut state = state_with_sql_storage(items_storage(&dir));
        state.console = collector.log().for_gadget("test-gadget");
        state.current_op = Some(OP);
        let rep = open_handle(&mut state).rep();

        let executed = state
            .execute_ok(handle(rep), attach_sql(&dir), vec![])
            .expect_err("SQLite runs the ATTACH");
        let queried = state
            .query_ok(handle(rep), attach_sql(&dir), vec![])
            .expect_err("SQLite runs the ATTACH");

        let records = failures(&collector, "gadget.cap.sql");
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].message, format!("execute failed: {executed}"));
        assert_eq!(records[1].message, format!("query failed: {queried}"));
        assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
        assert_eq!(records[0].op, Some(OP));
    }

    #[test]
    fn a_handle_the_table_does_not_know_is_recorded_for_both_calls() {
        use super::super::test_support::failures;

        let dir = tempfile::tempdir().expect("create temp dir");
        let collector = crate::console::Collector::new(true);
        let mut state = state_with_sql_storage(items_storage(&dir));
        state.console = collector.log().for_gadget("test-gadget");

        let executed = state
            .execute_ok(handle(9), "SELECT 1".to_string(), vec![])
            .expect_err("no such handle");
        let queried = state
            .query_ok(handle(9), "SELECT 1".to_string(), vec![])
            .expect_err("no such handle");

        assert!(executed.starts_with("resolve SQL handle: "), "{executed}");
        let records = failures(&collector, "gadget.cap.sql");
        assert_eq!(records[0].message, format!("execute failed: {executed}"));
        assert_eq!(records[1].message, format!("query failed: {queried}"));
    }

    // ─── what the host collects and how long it takes ─────

    /// Starts the budget of a call with `limit` of guest time and as much
    /// again for the host, as `CallTiming::begin` does for a real call.
    fn in_a_call_of(state: &mut GadgetState, limit: std::time::Duration) {
        state.budget.start(std::time::Instant::now(), limit, limit);
    }

    #[test]
    fn a_query_that_never_ends_stops_with_the_call_ceiling() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_of(&mut state, std::time::Duration::from_millis(100));

        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = state.query_ok(
                handle(rep),
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) \
                 SELECT count(*) FROM c"
                    .to_string(),
                vec![],
            );
            crate::best_effort::discard(
                sender.send(result.map(|rows| rows.len())),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the query ran past the call's ceiling");

        let message = result.expect_err("the count never finishes");
        assert!(
            message.contains("ran past the call's time limit"),
            "{message}"
        );
    }

    /// SQL runs on the host's CPU for the guest, so it counts as guest
    /// time: a call of 100 ms of guest time and a second of waiting stops
    /// the statement near the 100 ms.
    #[test]
    fn a_statement_stops_at_the_guest_time_left_not_at_the_ceiling() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_millis(100),
            std::time::Duration::from_secs(1),
        );
        let started = std::time::Instant::now();

        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = state.query_ok(
                handle(rep),
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) \
                 SELECT count(*) FROM c"
                    .to_string(),
                vec![],
            );
            crate::best_effort::discard(
                sender.send(result.map(|rows| rows.len())),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the query ran past every bound");

        result.expect_err("the count never finishes");
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(700),
            "stopped after {elapsed:?}, near the ceiling of 1.1 s and not the guest limit"
        );
    }

    /// The time a statement takes is guest time, so the guest time that is
    /// left drops by as much as the statement ran.
    #[test]
    fn a_statement_that_runs_a_while_lowers_the_guest_time_left_by_that_while() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_secs(10),
            std::time::Duration::from_secs(10),
        );
        let started = std::time::Instant::now();

        state
            .query_ok(
                handle(rep),
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 3000000) \
                 SELECT count(*) FROM c"
                    .to_string(),
                vec![],
            )
            .expect("the count finishes");

        let ran = started.elapsed();
        assert!(
            ran > std::time::Duration::from_millis(30),
            "the statement ran {ran:?}, too short to tell guest time from waiting: count more rows"
        );
        let left = state
            .budget
            .guest_time_left(std::time::Instant::now())
            .expect("a call runs");
        assert!(
            left + ran.mul_f64(0.9) < std::time::Duration::from_secs(10),
            "{left:?} are left after a statement of {ran:?}: it was credited as waiting"
        );
    }

    #[test]
    fn an_execute_that_never_ends_stops_with_the_call_ceiling() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_of(&mut state, std::time::Duration::from_millis(100));

        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = state.execute_ok(
                handle(rep),
                "INSERT INTO items (name) WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT 'n' || x FROM c"
                    .to_string(),
                vec![],
            );
            crate::best_effort::discard(
                sender.send(result),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the insert ran past the call's ceiling");

        let message = result.expect_err("the insert never finishes");
        assert!(
            message.contains("ran past the call's time limit"),
            "{message}"
        );
    }

    /// A statement without a loop runs on past its deadline, as SQLite
    /// never looks at the clock inside it. The call does not wait for it:
    /// it traps, and the budget names the limit the call ran past.
    #[test]
    fn a_statement_past_its_deadline_traps_the_call() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_of(&mut state, std::time::Duration::from_millis(100));
        let loop_free = format!(
            "SELECT {}",
            vec!["length(upper(hex(randomblob(4000000))))"; 150].join(" + ")
        );
        let started = std::time::Instant::now();

        let trap = HostSqlHandle::query(&mut state, handle(rep), loop_free, vec![])
            .map(|_| ())
            .expect_err("the call traps");

        let elapsed = started.elapsed();
        assert_eq!(
            trap.downcast_ref::<wasmtime::Trap>(),
            Some(&wasmtime::Trap::Interrupt)
        );
        assert!(
            elapsed < std::time::Duration::from_secs(1),
            "the call took {elapsed:?}"
        );
        assert!(!state.budget.aborted(), "the gadget was not turned off");
    }

    #[test]
    fn a_result_past_the_cap_is_too_large() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_of(&mut state, std::time::Duration::from_secs(8));

        let error = HostSqlHandle::query(
            &mut state,
            handle(rep),
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 20) \
             SELECT zeroblob(1000000) FROM c"
                .to_owned(),
            vec![],
        )
        .expect("the call does not trap")
        .expect_err("20 MB of rows is past the cap");

        assert!(matches!(error, SqlError::TooLarge), "{error:?}");
    }

    // ─── FTS5 rebuilds run on the call's time for rebuilds ──

    use std::time::{Duration, Instant};

    /// The unending read that a trigger runs for the tests that must stop
    /// it by a deadline.
    const ENDLESS: &str = "INSERT INTO items (name) SELECT count(*) FROM \
        (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT x FROM c)";

    /// A database with 3 000 documents, enough for a rebuild to run past
    /// SQLite's first look at a deadline, FTS5 tables over them and the
    /// objects a gadget can name like one.
    fn rebuild_storage(dir: &tempfile::TempDir) -> Arc<GuestDatabase> {
        let migrations = vec![
            "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);".to_owned(),
            "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
             INSERT INTO docs (body) SELECT 'word' || i FROM n;
             CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content_rowid='id');
             CREATE VIRTUAL TABLE own USING fts5(body);
             CREATE VIRTUAL TABLE old USING fts4(body);
             CREATE TABLE trig (trig TEXT);"
                .to_owned(),
            format!(
                "CREATE TRIGGER trig_loop AFTER INSERT ON trig BEGIN {ENDLESS}; END;
                 CREATE TABLE src (n);
                 CREATE VIEW vw AS SELECT n AS vw FROM src;
                 CREATE TRIGGER vw_loop INSTEAD OF INSERT ON vw BEGIN {ENDLESS}; END;
                 CREATE VIEW viewdocs AS WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c)
                   SELECT x AS id, 'w' AS body FROM c;
                 CREATE VIRTUAL TABLE viewed USING fts5(body, content='viewdocs', content_rowid='id');
                 CREATE TABLE computed (id INTEGER PRIMARY KEY,
                   body TEXT GENERATED ALWAYS AS (hex(zeroblob(1000))) VIRTUAL);
                 CREATE VIRTUAL TABLE computing USING fts5(body, content='computed', content_rowid='id');
                 CREATE VIRTUAL TABLE cascading USING fts5(body);
                 CREATE TABLE child (id REFERENCES cascading_data(id) ON DELETE CASCADE);
                 CREATE TRIGGER child_loop AFTER DELETE ON child BEGIN {ENDLESS}; END;"
            ),
        ];
        Arc::new(
            GuestDatabase::open(
                &dir.path().join("storage.sqlite3"),
                migrations,
                StatementBounds {
                    deadline: Instant::now() + Duration::from_secs(60),
                    max_result_bytes: MAX_RESULT_BYTES,
                    abort: None,
                },
                Arc::default(),
                crate::storage::DatabaseLimits::GADGET,
            )
            .expect("open database"),
        )
    }

    fn rebuild_of(table: &str) -> String {
        format!("INSERT INTO {table}({table}) VALUES('rebuild')")
    }

    /// A call whose guest time is spent: it began a second ago with 100 ms
    /// of guest time and 10 s of ceiling, and may spend `rebuild` on FTS5
    /// rebuilds. An ordinary statement has no time left in it.
    fn in_a_call_with_no_guest_time_left(state: &mut GadgetState, rebuild: Duration) {
        state.budget.start(
            Instant::now() - Duration::from_secs(1),
            Duration::from_millis(100),
            Duration::from_secs(10),
        );
        state.budget.allow_rebuilds(rebuild);
    }

    #[test]
    fn a_rebuild_runs_in_a_call_whose_guest_time_is_spent() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_with_no_guest_time_left(&mut state, Duration::from_secs(60));

        state
            .execute_ok(handle(rep), rebuild_of("notes"), vec![])
            .expect("the rebuild runs on the time for rebuilds");
        state
            .query_ok(handle(rep), rebuild_of("own"), vec![])
            .expect("a query of the statement runs on it as well");

        let left = state.budget.rebuild_time_left();
        assert!(
            left < Duration::from_secs(60),
            "{left:?}: nothing was taken"
        );
        assert!(left > Duration::from_secs(30), "{left:?}");
    }

    #[test]
    fn the_same_statement_in_a_call_without_time_for_rebuilds_runs_out_of_time() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_with_no_guest_time_left(&mut state, Duration::ZERO);

        let message = state
            .execute_ok(handle(rep), rebuild_of("notes"), vec![])
            .expect_err("a search call has no time for a rebuild");

        assert!(message.contains(DEADLINE_TEXT), "{message}");
    }

    #[test]
    fn what_is_not_an_fts5_rebuild_of_the_database_gets_the_ordinary_bounds() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let storage = Arc::clone(state.sql_storage.as_ref().expect("a database"));
        in_a_call_with_no_guest_time_left(&mut state, Duration::from_secs(60));

        for table in [
            "trig",
            "vw",
            "old",
            "viewed",
            "computing",
            "docs",
            "missing",
        ] {
            let ordinary = state.statement_bounds();
            let statement = state
                .statement_for(&storage, &rebuild_of(table), ordinary.clone())
                .expect("the look at the table answers");
            assert!(!statement.rebuild, "{table}");
            assert_eq!(
                statement.bounds.deadline, ordinary.bounds.deadline,
                "{table}"
            );
        }
        for text in [
            "SELECT 1",
            "INSERT INTO notes(notes) VALUES(?1)",
            "INSERT INTO notes(notes) VALUES('optimize')",
            "INSERT INTO notes(notes) VALUES('integrity-check')",
        ] {
            let ordinary = state.statement_bounds();
            let statement = state
                .statement_for(&storage, text, ordinary)
                .expect("the look answers");
            assert!(!statement.rebuild, "{text}");
        }
        for table in ["notes", "own"] {
            let ordinary = state.statement_bounds();
            let statement = state
                .statement_for(&storage, &rebuild_of(table), ordinary)
                .expect("the look answers");
            assert!(statement.rebuild, "{table}");
        }
    }

    #[test]
    fn a_trigger_cannot_run_on_the_time_for_rebuilds() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_with_no_guest_time_left(&mut state, Duration::from_secs(60));

        for table in ["trig", "vw"] {
            let message = state
                .execute_ok(handle(rep), rebuild_of(table), vec![])
                .expect_err("the trigger's loop is stopped by the spent call");
            assert!(message.contains(DEADLINE_TEXT), "{table}: {message}");
        }

        assert_eq!(state.budget.rebuild_time_left(), Duration::from_secs(60));
    }

    /// With foreign keys on, the rebuild's own delete of a shadow table
    /// cascades into a child, whose trigger runs any SQL.
    #[test]
    fn a_cascade_from_a_shadow_table_cannot_run_on_the_time_for_rebuilds() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        state
            .execute_ok(handle(rep), "PRAGMA foreign_keys = ON".to_string(), vec![])
            .expect("a gadget may turn foreign keys on");
        state
            .execute_ok(
                handle(rep),
                "INSERT INTO child VALUES (10)".to_string(),
                vec![],
            )
            .expect("the structure record of the index is row 10 of its data table");
        in_a_call_with_no_guest_time_left(&mut state, Duration::from_millis(300));

        let message = state
            .execute_ok(handle(rep), rebuild_of("cascading"), vec![])
            .expect_err("the trigger's loop is stopped by the spent call");

        assert!(message.contains(DEADLINE_TEXT), "{message}");
        assert_eq!(state.budget.rebuild_time_left(), Duration::from_millis(300));
    }

    /// The state of a call that has run a rebuild statement into the end of
    /// its bounds, which `sql_failure` ends.
    fn state_after_a_given_up(
        rebuild: bool,
        ends_at_ceiling: bool,
        turned_off: bool,
    ) -> GadgetState {
        let mut state = GadgetState::default_for_test();
        state.budget.start(
            Instant::now(),
            Duration::from_secs(10),
            Duration::from_secs(10),
        );
        state.budget.allow_rebuilds(Duration::from_secs(60));
        let statement = CallStatement {
            rebuild,
            ends_at_ceiling,
            ..state.statement_bounds()
        };

        let ended = state
            .sql_failure::<()>(
                "execute",
                &statement,
                GuestSqlError::Abandoned { turned_off },
            )
            .expect_err("a given-up statement ends the call");

        assert!(
            matches!(
                ended.downcast_ref::<wasmtime::Trap>(),
                Some(wasmtime::Trap::Interrupt)
            ),
            "{ended:?}"
        );
        state
    }

    #[test]
    fn a_rebuild_given_up_at_the_end_of_its_time_ends_the_call_with_that_mark() {
        let state = state_after_a_given_up(true, false, false);

        assert!(state.budget.rebuild_ran_out());
        assert!(!state.budget.stopped_at_ceiling());
    }

    #[test]
    fn a_given_up_statement_marks_only_what_ended_it() {
        // An ordinary statement at its ceiling, an ordinary one at the guest
        // time, and a rebuild a turn-off ended.
        let at_ceiling = state_after_a_given_up(false, true, false);
        assert!(at_ceiling.budget.stopped_at_ceiling());
        assert!(!at_ceiling.budget.rebuild_ran_out());

        let at_guest_time = state_after_a_given_up(false, false, false);
        assert!(!at_guest_time.budget.stopped_at_ceiling());
        assert!(!at_guest_time.budget.rebuild_ran_out());

        let turned_off = state_after_a_given_up(true, false, true);
        assert!(!turned_off.budget.rebuild_ran_out());
    }

    /// An expression index on a shadow table makes an FTS5 rebuild recurse
    /// without end, which aborts the process, so a gadget cannot make one.
    #[test]
    fn a_gadget_cannot_index_a_shadow_table_of_a_full_text_table() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();

        let message = state
            .execute_ok(
                handle(rep),
                "CREATE INDEX burn ON notes_data(length(hex(block)))".to_string(),
                vec![],
            )
            .expect_err("the index is refused");

        assert!(
            message.contains(
                "the index burn on notes_data is not allowed: indexes on the internal tables \
                 of the full-text table notes are not allowed"
            ),
            "{message}"
        );
        // The refusal leaves the connection as it was.
        state
            .execute_ok(handle(rep), rebuild_of("notes"), vec![])
            .expect("a rebuild still runs");
    }

    #[test]
    fn a_rebuild_left_with_little_time_may_use_the_calls_own() {
        let mut state = GadgetState::default_for_test();
        let now = Instant::now();
        state
            .budget
            .start(now, Duration::from_secs(10), Duration::from_secs(10));
        state.budget.allow_rebuilds(Duration::from_millis(300));
        state.budget.rebuild_ran(Duration::from_millis(299));
        let ordinary = state.statement_bounds();

        let statement = state.rebuild_statement(ordinary.clone());

        assert!(!statement.rebuild);
        assert_eq!(statement.bounds.deadline, ordinary.bounds.deadline);
        assert_eq!(statement.ends_at_ceiling, ordinary.ends_at_ceiling);
    }

    #[test]
    fn a_rebuild_with_its_time_left_runs_to_the_end_of_it() {
        let mut state = GadgetState::default_for_test();
        let now = Instant::now();
        state
            .budget
            .start(now, Duration::from_millis(100), Duration::from_secs(1));
        state.budget.allow_rebuilds(Duration::from_secs(300));
        let ordinary = state.statement_bounds();

        let statement = state.rebuild_statement(ordinary.clone());

        assert!(statement.rebuild);
        assert!(!statement.ends_at_ceiling);
        assert!(statement.bounds.deadline > ordinary.bounds.deadline + Duration::from_secs(250));
        assert!(statement.bounds.deadline < now + Duration::from_secs(301));
    }

    #[test]
    fn a_rebuild_takes_its_time_from_the_time_for_rebuilds_and_not_from_the_calls() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        state.budget.start(
            Instant::now(),
            Duration::from_secs(60),
            Duration::from_secs(30),
        );
        state.budget.allow_rebuilds(Duration::from_secs(60));
        let before = state
            .budget
            .guest_time_left(Instant::now())
            .expect("a call runs");

        state
            .execute_ok(handle(rep), rebuild_of("notes"), vec![])
            .expect("the rebuild runs");

        let left = state
            .budget
            .guest_time_left(Instant::now())
            .expect("a call runs");
        assert!(
            before - left < Duration::from_millis(50),
            "the rebuild was charged to the call: {before:?} then {left:?}"
        );
        assert!(state.budget.rebuild_time_left() < Duration::from_secs(60));
    }

    #[test]
    fn a_rebuild_that_runs_out_of_its_time_fails_with_its_own_text() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_with_no_guest_time_left(&mut state, Duration::from_nanos(1));

        let message = state
            .execute_ok(handle(rep), rebuild_of("notes"), vec![])
            .expect_err("a rebuild of 3 000 documents takes longer than a nanosecond");

        assert_eq!(
            message,
            "execute: the FTS5 rebuild used up the 0 s a call has for rebuilds"
        );
        assert_eq!(state.budget.rebuild_time_left(), Duration::ZERO);
    }

    #[test]
    fn a_turn_off_ends_a_rebuild() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(rebuild_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_with_no_guest_time_left(&mut state, Duration::from_secs(60));
        state.budget.abort_handle().set();

        let message = state
            .execute_ok(handle(rep), rebuild_of("notes"), vec![])
            .expect_err("the gadget is turned off");

        assert!(message.contains("turned off"), "{message}");
    }

    #[test]
    fn a_statement_that_waits_for_a_lock_past_its_limit_fails_as_busy() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = open_handle(&mut state).rep();
        in_a_call_of(&mut state, Duration::from_millis(100));
        let lock = crate::storage::raw_connection(&dir.path().join("storage.sqlite3"));
        lock.execute_batch("BEGIN IMMEDIATE")
            .expect("take the write lock");

        let executed = HostSqlHandle::execute(
            &mut state,
            handle(rep),
            "INSERT INTO items (name) VALUES ('waiting')".to_owned(),
            vec![],
        )
        .expect("the call does not trap");

        assert!(matches!(executed, Err(SqlError::Busy)), "{executed:?}");
    }

    #[test]
    fn typed_reads_a_busy_or_locked_database_as_busy() {
        for code in [
            rusqlite::ffi::ErrorCode::DatabaseBusy,
            rusqlite::ffi::ErrorCode::DatabaseLocked,
        ] {
            let failure = anyhow::Error::new(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error {
                    code,
                    extended_code: 0,
                },
                None,
            ))
            .context("execute");

            let error = typed(&failure, "execute: busy".to_owned());

            assert!(matches!(error, SqlError::Busy), "{code:?}: {error:?}");
        }
    }

    /// A database whose worker is gone, in a call that has time for rebuilds,
    /// so that the look at an FTS5 rebuild fails before the statement runs.
    fn state_with_an_unusable_database(dir: &tempfile::TempDir) -> (GadgetState, u32) {
        let storage = rebuild_storage(dir);
        storage
            .run_panicking()
            .expect_err("the worker fails and the database is given up");
        let mut state = state_with_sql_storage(storage);
        let rep = open_handle(&mut state).rep();
        in_a_call_of(&mut state, Duration::from_secs(10));
        state.budget.allow_rebuilds(Duration::from_secs(60));
        (state, rep)
    }

    #[test]
    fn a_database_that_is_no_longer_usable_fails_a_statement_as_other() {
        use super::super::test_support::failures;

        let dir = tempfile::tempdir().expect("create temp dir");
        let collector = crate::console::Collector::new(true);
        let (mut state, rep) = state_with_an_unusable_database(&dir);
        state.console = collector.log().for_gadget("test-gadget");

        let executed = HostSqlHandle::execute(&mut state, handle(rep), rebuild_of("notes"), vec![])
            .expect("the call does not trap")
            .expect_err("the database is unusable");
        let queried = HostSqlHandle::query(&mut state, handle(rep), rebuild_of("own"), vec![])
            .expect("the call does not trap")
            .expect_err("the database is unusable");

        assert_eq!(
            text_of(executed),
            "execute: the gadget's database is no longer usable"
        );
        assert_eq!(
            text_of(queried),
            "query: the gadget's database is no longer usable"
        );
        let records = failures(&collector, "gadget.cap.sql");
        assert_eq!(records.len(), 2, "{records:?}");
        assert!(records[0].message.contains("no longer usable"));
        assert!(records[1].message.contains("no longer usable"));
    }

    #[test]
    fn the_text_of_an_unusable_database_is_cut_to_four_kib() {
        let mut state = GadgetState::default_for_test();
        let statement = state.statement_bounds();

        let error = state
            .sql_failure::<()>(&"x".repeat(10_000), &statement, GuestSqlError::Unusable)
            .expect("an unusable database is an error of the call, not a trap")
            .expect_err("the call fails");

        let SqlError::Other(text) = error else {
            panic!("another failure, got {error:?}");
        };
        assert!(text.len() <= 4096, "{} bytes", text.len());
        assert!(text.starts_with("xxx"), "{text}");
    }

    #[test]
    fn a_vacuum_of_a_handle_the_table_does_not_know_is_refused_and_recorded() {
        use super::super::test_support::failures;

        let dir = tempfile::tempdir().expect("create temp dir");
        let collector = crate::console::Collector::new(true);
        let mut state = state_with_sql_storage(items_storage(&dir));
        state.console = collector.log().for_gadget("test-gadget");

        let refused = HostSqlHandle::vacuum(&mut state, handle(9))
            .expect("the call does not trap")
            .map_err(text_of)
            .expect_err("no such handle");

        assert!(refused.starts_with("resolve SQL handle: "), "{refused}");
        let records = failures(&collector, "gadget.cap.sql");
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].message, format!("vacuum failed: {refused}"));
    }
}
