// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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

/// The name of the case of `error`, as the WIT spells it.
fn case_of(error: &SqlError) -> &'static str {
    match error {
        SqlError::Full(_) => "full",
        SqlError::TooLarge(_) => "too-large",
        SqlError::Busy(_) => "busy",
        SqlError::Constraint(_) => "constraint",
        SqlError::InvalidStatement(_) => "invalid-statement",
        SqlError::Other(_) => "other",
    }
}

/// The text a gadget reads in `error`.
fn text_of(error: SqlError) -> String {
    match error {
        SqlError::Full(text)
        | SqlError::TooLarge(text)
        | SqlError::Busy(text)
        | SqlError::Constraint(text)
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
                max_result_bytes: MAX_SQL_RESULT_BYTES,
                max_value_bytes: MAX_SQL_VALUE_BYTES,
                abort: None,
            },
            Arc::default(),
            torchsnap_storage::DatabaseLimits::GADGET,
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

/// A gadget state whose database holds a table `blobs` and is bounded at
/// 64 KiB.
fn state_with_a_small_database(dir: &tempfile::TempDir) -> (GadgetState, u32) {
    let limits = torchsnap_storage::DatabaseLimits {
        max_bytes: 64 * 1024,
        ..torchsnap_storage::DatabaseLimits::GADGET
    };
    let storage = Arc::new(
        GuestDatabase::open(
            &dir.path().join("storage.sqlite3"),
            vec!["CREATE TABLE blobs (b BLOB);".into()],
            StatementBounds {
                deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
                max_result_bytes: MAX_SQL_RESULT_BYTES,
                max_value_bytes: MAX_SQL_VALUE_BYTES,
                abort: None,
            },
            Arc::default(),
            limits,
        )
        .expect("open database"),
    );
    let mut state = state_with_sql_storage(storage);
    let rep = open_handle(&mut state).rep();
    (state, rep)
}

/// Inserts 16 KiB rows until one fails, and returns its error. The first
/// inserts fit; the file reaches its bound within 64.
fn write_until_full(state: &mut GadgetState, rep: u32) -> SqlError {
    (0..64)
        .find_map(|_| {
            HostSqlHandle::execute(
                state,
                handle(rep),
                "INSERT INTO blobs VALUES (zeroblob(16384))".to_owned(),
                vec![],
            )
            .expect("the call does not trap")
            .err()
        })
        .expect("1 MiB went into a database bounded at 64 KiB")
}

#[test]
fn a_full_database_fails_as_full_with_the_call_and_sqlite_s_text() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (mut state, rep) = state_with_a_small_database(&dir);

    let full = write_until_full(&mut state, rep);

    assert_eq!(case_of(&full), "full");
    assert_eq!(
        text_of(full),
        "execute: execute SQL statement: database or disk is full: \
         Error code 13: database or disk is full"
    );
}

/// A single-row write past the bound makes SQLite roll back the
/// transaction, and the error of the write itself says so.
#[test]
fn a_full_write_that_ended_the_transaction_says_so_in_its_text() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (mut state, rep) = state_with_a_small_database(&dir);
    state
        .execute_ok(handle(rep), "BEGIN".into(), vec![])
        .expect("begin");

    let full = write_until_full(&mut state, rep);

    assert_eq!(case_of(&full), "full");
    let text = text_of(full);
    assert!(
        text.starts_with("execute: the statement failed and SQLite rolled the transaction back: "),
        "{text}"
    );
    assert!(text.contains("database or disk is full"), "{text}");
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

    assert_eq!(case_of(&error), "too-large");
    assert!(
        text_of(error).contains(torchsnap_gadget_sql::limits::TOO_LARGE),
        "the text names the limit"
    );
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
    state
        .budget
        .start(std::time::Instant::now(), std::time::Duration::from_secs(2));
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
    let collector = torchsnap_base::console::Collector::new(true);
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
    assert_eq!(
        records[0].message,
        format!("Could not complete sql execute: {executed}")
    );
    assert_eq!(
        records[1].message,
        format!("Could not complete sql query: {queried}")
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn a_handle_the_table_does_not_know_is_recorded_for_both_calls() {
    use super::super::test_support::failures;

    let dir = tempfile::tempdir().expect("create temp dir");
    let collector = torchsnap_base::console::Collector::new(true);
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
    assert_eq!(
        records[0].message,
        format!("Could not complete sql execute: {executed}")
    );
    assert_eq!(
        records[1].message,
        format!("Could not complete sql query: {queried}")
    );
}

// ─── what the host collects and how long it takes ─────

/// Starts the budget of a call with `limit`, as `CallTiming::begin` does for
/// a real call.
fn in_a_call_of(state: &mut GadgetState, limit: std::time::Duration) {
    state.budget.start(std::time::Instant::now(), limit);
}

#[test]
fn a_query_that_never_ends_stops_with_the_call_limit() {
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
        torchsnap_base::best_effort::discard(
            sender.send(result.map(|rows| rows.len())),
            "the test gave up waiting and dropped the receiver",
        );
    });
    let result = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the query ran past the call's limit");

    let message = result.expect_err("the count never finishes");
    assert!(
        message.contains("ran past the call's time limit"),
        "{message}"
    );
}

/// The statement gets the deadline of its call, so it ends when the call
/// does, and a statement that ran a while leaves the deadline where it was:
/// there is one clock, and no guest time that the statement could use up.
#[test]
fn a_statement_gets_the_deadline_of_its_call_and_does_not_move_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    let started = std::time::Instant::now();
    state
        .budget
        .start(started, std::time::Duration::from_secs(10));
    let deadline = started + std::time::Duration::from_secs(10);
    assert_eq!(state.statement_bounds().deadline, deadline);

    state
        .query_ok(
            handle(rep),
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 3000000) \
                 SELECT count(*) FROM c"
                .to_string(),
            vec![],
        )
        .expect("the count finishes");

    assert_eq!(state.statement_bounds().deadline, deadline);
}

/// A statement outside any call, which a guest cannot start, gets a minute.
#[test]
fn a_statement_outside_a_call_gets_a_minute() {
    let state = GadgetState::default_for_test();

    let before = std::time::Instant::now();
    let deadline = state.statement_bounds().deadline;

    assert!(deadline >= before + std::time::Duration::from_secs(59));
    assert!(deadline <= std::time::Instant::now() + std::time::Duration::from_secs(60));
}

#[test]
fn an_execute_that_never_ends_stops_with_the_call_limit() {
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
        torchsnap_base::best_effort::discard(
            sender.send(result),
            "the test gave up waiting and dropped the receiver",
        );
    });
    let result = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the insert ran past the call's limit");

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

/// Holds 75 MB in memory, as only a result past the host's own cap shows that
/// the host sets it.
#[test]
fn a_result_past_the_cap_is_too_large() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    in_a_call_of(&mut state, std::time::Duration::from_secs(8));

    let error = HostSqlHandle::query(
        &mut state,
        handle(rep),
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 5) \
             SELECT zeroblob(15000000) FROM c"
            .to_owned(),
        vec![],
    )
    .expect("the call does not trap")
    .expect_err("75 MB of rows is past the cap");

    assert_eq!(case_of(&error), "too-large");
    let text = text_of(error);
    assert!(
        text.starts_with("query: ") && text.contains("the result is larger than"),
        "{text}"
    );
}

/// The result and one value of it each have a bound of their own. The sizes,
/// 20 MB of rows and a value over 16 MiB, are those the host's own bounds
/// tell apart.
#[test]
fn a_query_may_return_more_than_the_longest_value_it_may_build() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    in_a_call_of(&mut state, std::time::Duration::from_secs(8));
    let mut query = |sql: String| {
        HostSqlHandle::query(&mut state, handle(rep), sql, vec![]).expect("the call does not trap")
    };

    let rows = query("SELECT zeroblob(10000000) UNION ALL SELECT zeroblob(10000000)".to_owned());
    let value = query(format!("SELECT zeroblob({})", MAX_SQL_VALUE_BYTES + 1));

    assert_eq!(rows.expect("20 MB of rows is within the cap").len(), 2);
    assert_eq!(
        case_of(&value.expect_err("the value is too long")),
        "too-large"
    );
}

// ─── what ends a call at the end of a statement's bounds ──

use std::time::{Duration, Instant};

#[test]
fn a_statement_given_up_ends_the_call_with_an_interrupt_and_no_turn_off() {
    let mut state = GadgetState::default_for_test();
    state.budget.start(Instant::now(), Duration::from_secs(10));

    let ended = state
        .sql_failure::<()>("execute", GuestSqlError::Abandoned { turned_off: false })
        .expect_err("a given-up statement ends the call");

    assert!(
        matches!(
            ended.downcast_ref::<wasmtime::Trap>(),
            Some(wasmtime::Trap::Interrupt)
        ),
        "{ended:?}"
    );
    assert!(!state.budget.aborted());
}

/// A database with 3 000 documents, enough for a rebuild to run past
/// SQLite's first look at a deadline, and an FTS5 table over them. A gadget
/// may not index the internal tables of that table.
fn fts_storage(dir: &tempfile::TempDir) -> Arc<GuestDatabase> {
    Arc::new(
        GuestDatabase::open(
            &dir.path().join("storage.sqlite3"),
            vec![
                "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT);
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
                 INSERT INTO docs (body) SELECT 'word' || i FROM n;
                 CREATE VIRTUAL TABLE notes USING fts5(body, content='docs', content_rowid='id');"
                    .to_owned(),
            ],
            StatementBounds {
                deadline: Instant::now() + Duration::from_secs(60),
                max_result_bytes: MAX_SQL_RESULT_BYTES,
                max_value_bytes: MAX_SQL_VALUE_BYTES,
                abort: None,
            },
            Arc::default(),
            torchsnap_storage::DatabaseLimits::GADGET,
        )
        .expect("open database"),
    )
}

/// A rebuild has no time of its own: in a call whose time is spent it
/// is given up at once and ends the call, like any statement.
#[test]
fn an_fts5_rebuild_runs_under_the_limit_of_the_call() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut state = state_with_sql_storage(fts_storage(&dir));
    let rep = open_handle(&mut state).rep();
    state.budget.start(
        Instant::now() - Duration::from_secs(1),
        Duration::from_millis(100),
    );

    let trap = HostSqlHandle::execute(
        &mut state,
        handle(rep),
        "INSERT INTO notes(notes) VALUES('rebuild')".to_owned(),
        vec![],
    )
    .expect_err("the call's time is spent, so the statement ends the call");

    assert_eq!(
        trap.downcast_ref::<wasmtime::Trap>(),
        Some(&wasmtime::Trap::Interrupt)
    );
}

/// An expression index on a shadow table makes an FTS5 rebuild recurse
/// without end, which aborts the process, so a gadget cannot make one.
#[test]
fn a_gadget_cannot_index_a_shadow_table_of_a_full_text_table() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut state = state_with_sql_storage(fts_storage(&dir));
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
        .execute_ok(
            handle(rep),
            "INSERT INTO notes(notes) VALUES('rebuild')".to_owned(),
            vec![],
        )
        .expect("a rebuild under the call's own limit still runs");
}

#[test]
fn a_statement_that_waits_for_a_lock_past_its_limit_fails_as_busy() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    in_a_call_of(&mut state, Duration::from_millis(100));
    let lock = torchsnap_storage::raw_connection(&dir.path().join("storage.sqlite3"));
    lock.execute_batch("BEGIN IMMEDIATE")
        .expect("take the write lock");

    let executed = HostSqlHandle::execute(
        &mut state,
        handle(rep),
        "INSERT INTO items (name) VALUES ('waiting')".to_owned(),
        vec![],
    )
    .expect("the call does not trap");

    let error = executed.expect_err("the lock is held");
    assert_eq!(case_of(&error), "busy");
    let text = text_of(error);
    assert!(
        text.starts_with("execute: ") && text.contains("database is locked"),
        "{text}"
    );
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

        assert_eq!(case_of(&error), "busy", "{code:?}");
        assert_eq!(text_of(error), "execute: busy", "{code:?}");
    }
}

/// A database whose worker is gone, in a call with time left.
fn state_with_an_unusable_database(dir: &tempfile::TempDir) -> (GadgetState, u32) {
    let storage = items_storage(dir);
    storage
        .run_panicking()
        .expect_err("the worker fails and the database is given up");
    let mut state = state_with_sql_storage(storage);
    let rep = open_handle(&mut state).rep();
    in_a_call_of(&mut state, Duration::from_secs(10));
    (state, rep)
}

#[test]
fn a_database_that_is_no_longer_usable_fails_a_statement_as_other() {
    use super::super::test_support::failures;

    let dir = tempfile::tempdir().expect("create temp dir");
    let collector = torchsnap_base::console::Collector::new(true);
    let (mut state, rep) = state_with_an_unusable_database(&dir);
    state.console = collector.log().for_gadget("test-gadget");

    let executed = HostSqlHandle::execute(
        &mut state,
        handle(rep),
        "INSERT INTO items (name) VALUES ('after')".to_owned(),
        vec![],
    )
    .expect("the call does not trap")
    .expect_err("the database is unusable");
    let queried = HostSqlHandle::query(
        &mut state,
        handle(rep),
        "SELECT name FROM items".to_owned(),
        vec![],
    )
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

    let error = state
        .sql_failure::<()>(&"x".repeat(10_000), GuestSqlError::Unusable)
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
    let collector = torchsnap_base::console::Collector::new(true);
    let mut state = state_with_sql_storage(items_storage(&dir));
    state.console = collector.log().for_gadget("test-gadget");

    let refused = HostSqlHandle::vacuum(&mut state, handle(9))
        .expect("the call does not trap")
        .map_err(text_of)
        .expect_err("no such handle");

    assert!(refused.starts_with("resolve SQL handle: "), "{refused}");
    let records = failures(&collector, "gadget.cap.sql");
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        format!("Could not complete sql vacuum: {refused}")
    );
}

// =========================================================
// Batches and transactions
// =========================================================

use bindings::torchsnap::host::sql_storage::{BeginMode, HostTransaction};

fn rows_of(names: &[&str]) -> Vec<Vec<Wit>> {
    names
        .iter()
        .map(|name| vec![Wit::Text((*name).to_owned())])
        .collect()
}

const INSERT_NAME: &str = "INSERT INTO items (name) VALUES (?)";

fn begin(state: &mut GadgetState, rep: u32) -> Resource<TransactionEntry> {
    HostSqlHandle::begin(state, handle(rep), BeginMode::Immediate)
        .expect("the call does not trap")
        .expect("the transaction begins")
}

fn transaction(rep: u32) -> Resource<TransactionEntry> {
    Resource::new_borrow(rep)
}

#[test]
fn a_batch_inserts_every_row_and_reports_how_many_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();

    let changed = HostSqlHandle::execute_batch(
        &mut state,
        handle(rep),
        INSERT_NAME.into(),
        rows_of(&["a", "b", "c"]),
    )
    .expect("the call does not trap")
    .expect("the batch runs");

    assert_eq!(changed, 3);
    assert_eq!(names(&mut state, rep), ["a", "b", "c"]);
}

#[test]
fn a_failing_row_reaches_the_gadget_with_its_index_and_the_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();

    let failure = HostSqlHandle::execute_batch(
        &mut state,
        handle(rep),
        INSERT_NAME.into(),
        vec![
            vec![Wit::Text("a".into())],
            vec![Wit::Null],
            vec![Wit::Text("c".into())],
        ],
    )
    .expect("the call does not trap")
    .expect_err("a name may not be null");

    assert_eq!(failure.row, Some(1));
    assert!(
        matches!(&failure.error, SqlError::Constraint(text) if text.contains("NOT NULL")),
        "{failure:?}"
    );
    assert_eq!(
        names(&mut state, rep),
        Vec::<String>::new(),
        "the batch is undone"
    );
}

#[test]
fn a_statement_a_batch_does_not_run_is_an_invalid_statement_without_a_row() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();

    let failure = HostSqlHandle::execute_batch(
        &mut state,
        handle(rep),
        "SELECT name FROM items WHERE name = ?".into(),
        rows_of(&["a"]),
    )
    .expect("the call does not trap")
    .expect_err("a select is no batch statement");

    assert_eq!(failure.row, None);
    assert!(
        matches!(failure.error, SqlError::InvalidStatement(_)),
        "{failure:?}"
    );
}

#[test]
fn a_batch_failure_is_recorded_with_the_text_the_gadget_gets() {
    use super::super::test_support::{OP, failures};

    let dir = tempfile::tempdir().expect("tempdir");
    let collector = torchsnap_base::console::Collector::new(true);
    let mut state = state_with_sql_storage(items_storage(&dir));
    state.console = collector.log().for_gadget("test-gadget");
    state.current_op = Some(OP);
    let rep = open_handle(&mut state).rep();

    let failure = HostSqlHandle::execute_batch(&mut state, handle(rep), "SELECT 1".into(), vec![])
        .expect("the call does not trap")
        .expect_err("a select is no batch statement");

    let records = failures(&collector, "gadget.cap.sql");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        format!(
            "Could not complete sql execute-batch: {}",
            text_of(failure.error)
        )
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
}

#[test]
fn a_batch_past_its_call_limit_traps_the_call_like_a_statement_given_up() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    in_a_call_of(&mut state, std::time::Duration::from_millis(1));
    std::thread::sleep(std::time::Duration::from_millis(400));

    let trap =
        HostSqlHandle::execute_batch(&mut state, handle(rep), INSERT_NAME.into(), rows_of(&["a"]))
            .map(|_| ())
            .expect_err("a batch given up ends the call with a trap");

    assert_eq!(
        trap.downcast_ref::<wasmtime::Trap>(),
        Some(&wasmtime::Trap::Interrupt)
    );
}

#[test]
fn a_transaction_commits_the_rows_of_its_batches() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();

    let held = begin(&mut state, rep).rep();
    HostSqlHandle::execute_batch(
        &mut state,
        handle(rep),
        INSERT_NAME.into(),
        rows_of(&["a", "b"]),
    )
    .expect("no trap")
    .expect("the batch joins the transaction");
    HostTransaction::commit(&mut state, transaction(held))
        .expect("no trap")
        .expect("commits");

    assert_eq!(names(&mut state, rep), ["a", "b"]);
}

#[test]
fn a_transaction_rolls_back_on_request() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();

    let held = begin(&mut state, rep).rep();
    insert(&mut state, rep, "a");
    HostTransaction::rollback(&mut state, transaction(held))
        .expect("no trap")
        .expect("rolls back");

    assert_eq!(names(&mut state, rep), Vec::<String>::new());
}

#[test]
fn dropping_a_transaction_rolls_it_back_at_once_and_forgets_its_rep() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    let held = begin(&mut state, rep);
    insert(&mut state, rep, "a");
    assert_eq!(state.transaction_reps, [held.rep()]);

    HostTransaction::drop(&mut state, held).expect("drops");

    assert!(state.transaction_reps.is_empty());
    assert_eq!(names(&mut state, rep), Vec::<String>::new());
    // A transaction of the gadget's own begins: nothing is left open.
    state
        .execute_ok(handle(rep), "BEGIN".into(), vec![])
        .expect("nothing is open");
}

#[test]
fn a_second_begin_while_one_is_open_is_an_invalid_statement() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    let _first = begin(&mut state, rep);

    let second = HostSqlHandle::begin(&mut state, handle(rep), BeginMode::Deferred)
        .expect("the call does not trap");

    assert!(matches!(second, Err(SqlError::InvalidStatement(_))));
    assert_eq!(
        state.transaction_reps.len(),
        1,
        "the refused begin pushed nothing"
    );
}

#[test]
fn transaction_statements_are_invalid_while_a_transaction_is_open() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    let _held = begin(&mut state, rep);

    for sql in ["BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT a", "RELEASE a"] {
        let refused = state.execute_ok(handle(rep), sql.into(), vec![]);
        assert!(refused.is_err(), "{sql} ran");
        let refused = state.query_ok(handle(rep), sql.into(), vec![]);
        assert!(refused.is_err(), "{sql} ran as a query");
    }
}

#[test]
fn the_end_of_the_instance_rolls_back_a_transaction_the_gadget_still_holds() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    let held = begin(&mut state, rep).rep();
    insert(&mut state, rep, "a");

    state.drain_transactions();

    assert!(state.transaction_reps.is_empty());
    assert!(
        state
            .wasi_table
            .get::<TransactionEntry>(&transaction(held))
            .is_err(),
        "the entry is gone from the table"
    );
    let storage = state.sql_storage.clone().expect("the storage is still set");
    assert!(
        !storage.rollback_open_transaction().expect("runs"),
        "the drain already rolled it back"
    );
}

// =========================================================
// A transaction SQLite rolled back
// =========================================================

/// Fails on a name that may not be null and makes SQLite roll back the
/// transaction it runs in.
const ROLLING_BACK: &str = "INSERT OR ROLLBACK INTO items (name) VALUES (NULL)";

#[test]
fn a_gadget_reads_sqlite_s_rollback_of_its_transaction_and_ends_it_with_rollback() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    state
        .execute_ok(handle(rep), "BEGIN".into(), vec![])
        .expect("begin");
    insert(&mut state, rep, "a");

    let failed = HostSqlHandle::execute(&mut state, handle(rep), ROLLING_BACK.into(), vec![])
        .expect("the call does not trap");
    let next = HostSqlHandle::execute(
        &mut state,
        handle(rep),
        INSERT_NAME.into(),
        vec![Wit::Text("b".into())],
    )
    .expect("the call does not trap");
    state
        .execute_ok(handle(rep), "ROLLBACK".into(), vec![])
        .expect("the rollback ends it");
    insert(&mut state, rep, "c");

    assert!(
        matches!(&failed, Err(SqlError::Constraint(text))
            if text.starts_with("execute: the statement failed and SQLite rolled the transaction back: ")),
        "{failed:?}"
    );
    assert!(
        matches!(&next, Err(SqlError::InvalidStatement(text))
            if text.contains("end it with ROLLBACK before running another statement")),
        "{next:?}"
    );
    assert_eq!(names(&mut state, rep), ["c"]);
}

#[test]
fn a_gadget_s_commit_of_a_transaction_sqlite_rolled_back_fails_and_ends_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state_with_sql_storage(items_storage(&dir));
    let rep = open_handle(&mut state).rep();
    let held = begin(&mut state, rep).rep();
    insert(&mut state, rep, "a");
    state
        .execute_ok(handle(rep), ROLLING_BACK.into(), vec![])
        .expect_err("the name may not be null");

    let read = HostSqlHandle::query(
        &mut state,
        handle(rep),
        "SELECT name FROM items".into(),
        vec![],
    )
    .expect("the call does not trap");
    let commit = HostTransaction::commit(&mut state, transaction(held)).expect("no trap");
    insert(&mut state, rep, "b");

    assert!(
        matches!(&read, Err(SqlError::InvalidStatement(text))
            if text.contains("end it with its rollback")),
        "{read:?}"
    );
    assert!(
        matches!(&commit, Err(SqlError::InvalidStatement(text))
            if text.starts_with("commit: nothing was committed: SQLite rolled the transaction back")),
        "{commit:?}"
    );
    assert_eq!(names(&mut state, rep), ["b"]);
}

// ─── a vacuum has no time limit ───────────────────────

use crate::runtime::epoch::{CallBudget, CallTiming, EpochTicker, Verdict};
use crate::runtime::limits::{CallClass, GuestLimits};
use crate::runtime::slow::{Ended, SlowCallReport};
use wasmtime::Store;

/// Rows enough for a VACUUM to pass the interval of SQLite instructions in
/// which the host looks for a limit or a turn-off. A VACUUM of 400 rows is
/// looked at once, one of 200 rows never.
const ROWS: u32 = 1_000;

/// A state on a database of `rows` rows of 512 bytes with half of them
/// deleted, so that a VACUUM shrinks it, and the handle's rep.
fn state_with_free_pages(dir: &tempfile::TempDir, rows: u32) -> (GadgetState, u32) {
    let mut state = state_with_sql_storage(items_storage(dir));
    let rep = open_handle(&mut state).rep();
    state
        .execute_ok(
            handle(rep),
            format!(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) \
                 INSERT INTO items (name) SELECT printf('%.*c', 512, 'x') FROM n"
            ),
            vec![],
        )
        .expect("fill");
    state
        .execute_ok(
            handle(rep),
            format!("DELETE FROM items WHERE id > {}", rows / 2),
            vec![],
        )
        .expect("empty half of it");
    (state, rep)
}

fn database_bytes(state: &GadgetState) -> u64 {
    state
        .sql_storage
        .as_ref()
        .expect("the state has a database")
        .database_bytes()
        .expect("read the size")
}

fn item_count(state: &mut GadgetState, rep: u32) -> usize {
    names(state, rep).len()
}

/// Runs a VACUUM in a call of `class` whose limit is zero, as
/// `CallTiming::begin` starts one.
fn vacuum_in_a_call_without_time(class: CallClass) -> (Result<(), String>, u64, u64) {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (mut state, _rep) = state_with_free_pages(&dir, ROWS);
    let before = database_bytes(&state);
    // A call that can be turned off, as every instance's is.
    state.budget.abort_handle();
    let mut store = Store::new(&wasmtime::Engine::default(), state);
    let limits = GuestLimits {
        long: std::time::Duration::ZERO,
        teardown: std::time::Duration::ZERO,
        ..GuestLimits::default()
    };
    let ticker = EpochTicker::start(limits.tick, || true).expect("the ticker thread starts");
    let timing = CallTiming::new(ticker, limits, Arc::default());
    let _running = timing.begin(&mut store, class, "update", Arc::new(Unheard));

    let state = store.data_mut();
    let rep = state.sql_handle_reps[0];
    let vacuumed = HostSqlHandle::vacuum(state, handle(rep))
        .expect("the call does not trap")
        .map_err(text_of);

    (vacuumed, before, database_bytes(state))
}

struct Unheard;

impl SlowCallReport for Unheard {
    fn slow(&self, _: &'static str, _: std::time::Duration, _: std::time::Duration) {}

    fn ended(&self, _: &'static str, _: std::time::Duration, _: Ended) {}
}

#[test]
fn a_vacuum_runs_past_the_call_s_time_limit() {
    let (vacuumed, before, after) = vacuum_in_a_call_without_time(CallClass::Long);

    vacuumed.expect("the VACUUM has no time limit");
    assert!(after < before, "{after} of {before}");
}

#[test]
fn a_vacuum_in_a_teardown_call_keeps_the_call_s_time_limit() {
    let (vacuumed, before, after) = vacuum_in_a_call_without_time(CallClass::Teardown);

    let message = vacuumed.expect_err("a teardown call has no time to spare");
    assert!(
        message.contains("ran past the call's time limit"),
        "{message}"
    );
    assert_eq!(after, before);
}

#[test]
fn a_turn_off_stops_a_vacuum_and_keeps_the_data() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let (mut state, rep) = state_with_free_pages(&dir, ROWS);
    in_a_call_of(&mut state, std::time::Duration::from_secs(60));
    state.budget.abort_handle().set();

    let vacuumed = HostSqlHandle::vacuum(&mut state, handle(rep)).expect("no trap");

    vacuumed
        .map_err(text_of)
        .expect_err("the gadget is turned off");
    // The next call is not turned off, so it can look.
    state.budget = CallBudget::new(std::time::Duration::from_millis(5));
    assert_eq!(item_count(&mut state, rep), ROWS as usize / 2);
}

#[test]
fn after_a_vacuum_the_call_still_ends_at_its_limit() {
    let dir = tempfile::tempdir().expect("create temp dir");
    // Four times the rows of the other VACUUM tests: the check below compares
    // the time the clock was held with the time of the whole call, and what
    // the host does around a short VACUUM can be more than half of it on a
    // loaded machine.
    let (mut state, rep) = state_with_free_pages(&dir, 4 * ROWS);
    state.budget.abort_handle();
    let limit = std::time::Duration::from_millis(100);
    in_a_call_of(&mut state, limit);
    let started = std::time::Instant::now();

    let deadline = state.budget.deadline().expect("a call runs");

    HostSqlHandle::vacuum(&mut state, handle(rep))
        .expect("the call does not trap")
        .map_err(text_of)
        .expect("the VACUUM runs");
    let vacuumed = started.elapsed();
    // The clock was held while the VACUUM ran, not only for a moment
    // before it. Half of the measured time leaves room for what the host
    // does around the statement.
    let moved = state.budget.deadline().expect("a call runs") - deadline;
    assert!(moved >= vacuumed / 2, "{moved:?} of {vacuumed:?}");
    let endless = state.query_ok(
        handle(rep),
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c"
            .to_string(),
        vec![],
    );

    let message = endless.map(|rows| rows.len()).expect_err("never finishes");
    assert!(
        message.contains("ran past the call's time limit"),
        "{message}"
    );
    // What the epoch callback asks: the clock went on after the VACUUM.
    assert_eq!(
        state.budget.verdict(started + vacuumed + limit),
        Verdict::Stop
    );
}
