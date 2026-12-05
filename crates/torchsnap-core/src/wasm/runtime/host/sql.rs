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
    fn connection(&mut self) -> wasmtime::Result<Resource<SqlHandleEntry>> {
        // The interface gate admits the import only for a gadget with the
        // SQL cap, and the bridge opens the database before any guest
        // code runs, so only an instance built outside `enable()` lands
        // here without one.
        let storage = self
            .sql_storage
            .as_ref()
            .ok_or_else(|| wasmtime::Error::msg("the gadget's database is not open"))?;

        let entry = SqlHandleEntry {
            storage: Arc::clone(storage),
        };
        let handle = self.wasi_table.push(entry).context("open a SQL handle")?;

        self.sql_handle_reps.push(handle.rep());

        Ok(handle)
    }
}

/// The most one query may collect, and the longest value a statement may
/// build, on behalf of a gadget.
pub(crate) const MAX_RESULT_BYTES: usize = torchsnap_gadget_ui::limits::SQL_RESULT_BYTES;

/// How long a statement may run when no call is running, which a guest
/// cannot reach.
const NO_CALL_STATEMENT: std::time::Duration = std::time::Duration::from_secs(60);

/// The limits of one statement, and whether its deadline is the call's
/// ceiling rather than the guest time the call has left.
struct CallStatement {
    bounds: StatementBounds,
    ends_at_ceiling: bool,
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
        }
    }

    /// What a failed SQL call gives the guest. A statement that was given
    /// up ends the call with a trap, which `bound_hit` explains by the
    /// budget: the gadget is turned off as for any call past its limit. So
    /// does a statement that needed more memory than the gadget's
    /// connection may hold. Any other failure reaches the gadget as text,
    /// and the host records the same text.
    fn sql_failure<T>(
        &mut self,
        call: &str,
        statement: &CallStatement,
        error: GuestSqlError,
    ) -> wasmtime::Result<Result<T, String>> {
        let message = format!("{call}: {error}");
        self.log_cap_error("gadget.cap.sql", call, &message);
        match error {
            GuestSqlError::Abandoned { turned_off } => {
                if !turned_off && statement.ends_at_ceiling {
                    self.budget.mark_ceiling_reached();
                }
                Err(wasmtime::Trap::Interrupt.into())
            }
            GuestSqlError::OutOfMemory { budget } => {
                Err(wasmtime::Error::new(SqlMemoryBound { budget }))
            }
            GuestSqlError::Failed(_) | GuestSqlError::Unusable => Ok(Err(message)),
        }
    }

    /// The error text of a SQL call refused before it reached the database.
    fn refused(&self, call: &str, message: String) -> String {
        self.log_cap_error("gadget.cap.sql", call, &message);
        message
    }
}

impl bindings::torchsnap::host::sql_storage::HostSqlHandle for GadgetState {
    fn execute(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        sql: String,
        params: Vec<bindings::torchsnap::host::sql_storage::SqlValue>,
    ) -> wasmtime::Result<Result<u64, String>> {
        let storage = match self.wasi_table.get(&handle) {
            Ok(entry) => Arc::clone(&entry.storage),
            Err(e) => {
                return Ok(Err(
                    self.refused("execute", format!("resolve SQL handle: {e}"))
                ));
            }
        };
        let native_params: Vec<HostSqlValue> = params.into_iter().map(Into::into).collect();
        let statement = self.statement_bounds();
        match storage.execute(sql, native_params, statement.bounds.clone()) {
            Ok(n) => Ok(Ok(n as u64)),
            Err(error) => self.sql_failure("execute", &statement, error),
        }
    }

    fn query(
        &mut self,
        handle: Resource<SqlHandleEntry>,
        sql: String,
        params: Vec<bindings::torchsnap::host::sql_storage::SqlValue>,
    ) -> wasmtime::Result<Result<Vec<Vec<bindings::torchsnap::host::sql_storage::SqlValue>>, String>>
    {
        let storage = match self.wasi_table.get(&handle) {
            Ok(entry) => Arc::clone(&entry.storage),
            Err(e) => {
                return Ok(Err(
                    self.refused("query", format!("resolve SQL handle: {e}"))
                ));
            }
        };
        let native_params: Vec<HostSqlValue> = params.into_iter().map(Into::into).collect();
        let statement = self.statement_bounds();
        match storage.query(sql, native_params, statement.bounds.clone()) {
            Ok(rows) => Ok(Ok(rows
                .into_iter()
                .map(|row| row.into_iter().map(Into::into).collect())
                .collect())),
            Err(error) => self.sql_failure("query", &statement, error),
        }
    }

    fn vacuum(&mut self, handle: Resource<SqlHandleEntry>) -> wasmtime::Result<Result<(), String>> {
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
    use bindings::torchsnap::host::sql_storage::{Host, HostSqlHandle, SqlValue as Wit};

    /// A gadget state whose only capability is SQL storage, the
    /// one capability these host imports read.
    fn state_with_sql_storage(storage: Arc<GuestDatabase>) -> GadgetState {
        GadgetState {
            sql_storage: Some(storage),
            ..GadgetState::default_for_test()
        }
    }

    #[test]
    fn a_connection_without_an_open_database_is_an_error_not_a_panic() {
        let mut state = GadgetState::default_for_test();

        let error = state
            .connection()
            .map(|_| ())
            .expect_err("no database was opened");

        assert_eq!(error.to_string(), "the gadget's database is not open");
        assert!(state.sql_handle_reps.is_empty());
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
            HostSqlHandle::execute(self, handle, sql, params).expect("the call does not trap")
        }

        fn query_ok(
            &mut self,
            handle: Resource<SqlHandleEntry>,
            sql: String,
            params: Vec<Wit>,
        ) -> Result<Vec<Vec<Wit>>, String> {
            HostSqlHandle::query(self, handle, sql, params).expect("the call does not trap")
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

    #[test]
    fn a_gadgets_vacuum_runs_and_inside_a_transaction_gets_sqlites_text() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = state.connection().expect("a handle").rep();
        insert(&mut state, rep, "kept");

        HostSqlHandle::vacuum(&mut state, handle(rep))
            .expect("the call does not trap")
            .expect("the VACUUM runs");
        state
            .execute_ok(handle(rep), "BEGIN".to_string(), vec![])
            .expect("begin");
        let refused = HostSqlHandle::vacuum(&mut state, handle(rep))
            .expect("the call does not trap")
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
        let rep = state.connection().expect("a handle").rep();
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
        let rep = state.connection().expect("a handle").rep();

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
        let rep = state.connection().expect("a handle").rep();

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
        let rep = state.connection().expect("a handle").rep();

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
        let rep = state.connection().expect("a handle").rep();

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
        let rep = state.connection().expect("a handle").rep();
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
        let rep = state.connection().expect("a handle").rep();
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
        let rep = state.connection().expect("a handle").rep();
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
        let rep = state.connection().expect("a handle").rep();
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
        let rep = state.connection().expect("a handle").rep();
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
    fn rows_past_16_mib_stop_the_query() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = state_with_sql_storage(items_storage(&dir));
        let rep = state.connection().expect("a handle").rep();
        in_a_call_of(&mut state, std::time::Duration::from_secs(8));

        let message = state
            .query_ok(
                handle(rep),
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 20) \
                 SELECT zeroblob(1000000) FROM c"
                    .to_string(),
                vec![],
            )
            .expect_err("20 MB of rows is past the cap");

        assert!(
            message.contains("the result is larger than 16777216 bytes"),
            "{message}"
        );
    }
}
