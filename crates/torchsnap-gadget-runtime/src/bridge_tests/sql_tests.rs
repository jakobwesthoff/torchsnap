// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget's database and its transactions.

use super::super::*;
use super::support::*;
use crate::runtime::WasmRuntime;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_services::gadget_source::source::DirectorySource;

// =========================================================
// Building and enabling a bridge
// =========================================================

/// Build caps for a bridge for tests that verify SQL storage across
/// enable cycles. Reads SQL storage from the bridge's provisioned caps.
fn build_test_caps(
    bridge: &WasmGadgetBridge,
) -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    test_caps_with_sql(bridge.slot.caps.sql_storage.clone())
}

// =========================================================
// A transaction an instance left open
// =========================================================

/// The SQL transaction fixture over a database of its own in
/// `app_data`, and the collector of its records.
fn sql_transaction_bridge(
    app_data: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget");
    let migration = std::fs::read_to_string(fixture_path.join("migrations/001_init.sql"))
        .expect("read the migration");
    sql_transaction_bridge_migrating(app_data, migration, std::time::Duration::from_secs(10))
}

/// The SQL transaction fixture whose database at
/// `app_data/storage.sqlite3` is brought up by `migration`, which may
/// run for `limit`.
fn sql_transaction_bridge_migrating(
    app_data: &std::path::Path,
    migration: String,
    limit: std::time::Duration,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    sql_transaction_bridge_on(test_runtime(), app_data, migration, limit)
}

/// [`sql_transaction_bridge_migrating`] on `runtime`, for a test that
/// needs other limits for the gadget's calls.
fn sql_transaction_bridge_on(
    runtime: Arc<WasmRuntime>,
    app_data: &std::path::Path,
    migration: String,
    limit: std::time::Duration,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let caps = test_caps_with_sql(Some(Arc::new(
        torchsnap_gadget_services::caps::SqlStorageCap::new(
            app_data.join("storage.sqlite3"),
            vec![migration],
            limit,
        ),
    )));
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        source.manifest().clone(),
        runtime,
        unheard_links(&source, context),
        source,
        app_data,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    (bridge, collector)
}

/// What the running fixture answers when it begins a transaction of
/// its own, and how many rows of `items` it sees.
fn begin_and_count(bridge: &WasmGadgetBridge) -> (Result<String, String>, String) {
    let instance = bridge.current_instance().expect("the gadget runs");
    let began = instance
        .probe("begin", "{}")
        .expect("the call does not trap");
    let count = instance
        .probe("count", "{}")
        .expect("the call does not trap")
        .expect("the gadget counts");
    (began, count)
}

#[test]
fn a_crash_rolls_back_the_transaction_its_call_left_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    bridge
        .execute("open-and-trap", None)
        .expect_err("the call traps with its transaction open");
    assert!(!bridge.instance_is_some(), "the crash ended the instance");
    bridge.enable().expect("the gadget is turned on again");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();
}

#[test]
fn a_disable_rolls_back_the_transaction_a_call_left_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    bridge
        .execute("open", None)
        .expect("the call returns with its transaction open");
    bridge.disable();
    bridge.enable().expect("the gadget is turned on again");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();
}

#[test]
fn a_failed_enable_rolls_back_the_transaction_it_left_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    // A first start creates the database. The flag goes in through a
    // connection of the test's own, as the gadget's connections are
    // its instances'.
    bridge.enable().expect("the fixture enables");
    bridge.disable();
    torchsnap_storage::raw_connection(&tmp.path().join("storage.sqlite3"))
        .execute("INSERT INTO control (flag) VALUES ('fail-enable')", [])
        .expect("ask the next enable to fail");

    let error = bridge
        .enable()
        .expect_err("the enable fails with its transaction open");
    assert!(
        format!("{error:#}").contains("asked to fail with a transaction open"),
        "{error:#}"
    );
    bridge
        .enable()
        .expect("the flag was taken, so this enable runs");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();
}

#[test]
fn a_rolled_back_transaction_leaves_a_warning_about_the_gadget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    bridge
        .execute("open", None)
        .expect("the call returns with its transaction open");
    bridge.disable();

    let warnings: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| {
            record.level == torchsnap_base::console::Level::Warn
                && record.target == "gadget.cap.sql"
        })
        .map(|record| (record.gadget.clone(), record.message.clone()))
        .collect();
    assert_eq!(
        warnings,
        [(
            Some("sql-transaction-gadget".to_owned()),
            "Rolled back the SQL transaction the gadget left open".to_owned()
        )]
    );
}

/// Fails on any record about the database but the one the open writes when
/// it ran the fixture's migration.
fn assert_only_the_migration_is_recorded(collector: &torchsnap_base::console::Collector) {
    let messages: Vec<String> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.cap.sql")
        .map(|record| record.message.to_string())
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].starts_with("Migrated the database of "),
        "{messages:?}"
    );
}

#[test]
fn an_instance_that_closed_its_transactions_ends_without_a_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();

    assert_only_the_migration_is_recorded(&collector);
}

// =========================================================
// A transaction a task holds
// =========================================================

/// The transaction task fixture over a database of its own in `app_data`,
/// enabled, and the collector of its records.
fn transaction_task_bridge(
    app_data: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    sql_fixture_bridge("transaction-task-gadget", app_data)
}

/// The fixture `fixture`, which has a `[storage.sql]` table of one
/// migration, over a database of its own in `app_data`, enabled, and the
/// collector of its records.
fn sql_fixture_bridge(
    fixture: &str,
    app_data: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let migration = std::fs::read_to_string(fixture_path.join("migrations/001_init.sql"))
        .expect("read the migration");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let caps = test_caps_with_sql(Some(Arc::new(
        torchsnap_gadget_services::caps::SqlStorageCap::new(
            app_data.join("storage.sqlite3"),
            vec![migration],
            std::time::Duration::from_secs(10),
        ),
    )));
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        source.manifest().clone(),
        test_runtime(),
        unheard_links(&source, context),
        source,
        app_data,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    bridge.enable().expect("the fixture enables");
    (bridge, collector)
}

/// Whether a connection of the test's own can start a write transaction
/// now, as another process could: the gadget holds the database's one
/// writer while its transaction is open.
fn writer_lock_is_free(app_data: &std::path::Path) -> bool {
    let connection = torchsnap_storage::raw_connection(&app_data.join("storage.sqlite3"));
    connection
        .busy_timeout(std::time::Duration::ZERO)
        .expect("no waiting for the lock");
    let free = connection.execute_batch("BEGIN IMMEDIATE").is_ok();
    if free {
        connection
            .execute_batch("ROLLBACK")
            .expect("the probe ends its own transaction");
    }
    free
}

/// [`writer_lock_is_free`] and the committed rows of `items`.
fn writer_is_free(app_data: &std::path::Path) -> (bool, i64) {
    let free = writer_lock_is_free(app_data);
    let rows = torchsnap_storage::raw_connection(&app_data.join("storage.sqlite3"))
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .expect("count the committed rows");
    (free, rows)
}

#[test]
fn a_task_that_holds_a_transaction_across_a_sleep_keeps_the_writer_until_it_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());

    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");

    assert_eq!(writer_is_free(tmp.path()), (false, 0));
    bridge.disable();
}

#[test]
fn a_cancelled_task_leaves_no_open_transaction() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the task holds its transaction"
    );

    Gadget::settings_action(&bridge, "cancel", None).expect("the task is cancelled");

    assert_eq!(
        writer_is_free(tmp.path()),
        (true, 0),
        "the drop rolled the row back at once"
    );
    bridge.disable();
}

#[test]
fn a_replaced_task_leaves_no_open_transaction() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the task holds its transaction"
    );

    Gadget::settings_action(&bridge, "replace", None).expect("the task is replaced");

    assert_eq!(writer_is_free(tmp.path()), (true, 0));
    bridge.disable();
}

#[test]
fn a_cancelled_task_that_began_with_a_begin_statement_leaves_it_open_until_the_instance_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold-begin-statement", None).expect("the task starts");

    Gadget::settings_action(&bridge, "cancel", None).expect("the task is cancelled");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the host cannot tie a `BEGIN` statement to the task"
    );
    bridge.disable();

    assert_eq!(writer_is_free(tmp.path()), (true, 0));
}

#[test]
fn the_end_of_the_instance_ends_the_task_and_with_it_the_transaction_it_holds() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the task holds its transaction"
    );

    bridge.disable();

    assert_eq!(writer_is_free(tmp.path()), (true, 0));
    // The disable ends the task first, which drops the transaction and
    // rolls it back; nothing is left for the end of the instance to warn of.
    assert_only_the_migration_is_recorded(&collector);
}

// =========================================================
// A job of the SDK
// =========================================================

/// What a test sees of the job fixture's `fill` job from a connection of
/// its own: the rows written and the phase of its status row, `None` before
/// the first chunk committed.
///
/// Both reads share one read transaction. Outside it each statement reads
/// its own snapshot, so a chunk that commits between them pairs the count
/// before it with the phase after it: a finished job then seems to have
/// lost the rows of its last chunk.
fn fill_state(app_data: &std::path::Path) -> (i64, Option<String>) {
    let connection = torchsnap_storage::raw_connection(&app_data.join("storage.sqlite3"));
    let snapshot = connection
        .unchecked_transaction()
        .expect("begin a read transaction");
    let numbers = snapshot
        .query_row("SELECT count(*) FROM numbers", [], |row| row.get(0))
        .expect("count the rows of the job");
    // Before the first chunk committed there is no status table yet.
    let phase = snapshot
        .query_row(
            "SELECT phase FROM _torchsnap_jobs WHERE key = 'fill'",
            [],
            |row| row.get(0),
        )
        .ok();
    (numbers, phase)
}

/// Poll `probe` until it returns `Some`, for at most `limit`.
fn wait_for<T>(limit: std::time::Duration, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + limit;
    loop {
        if let Some(found) = probe() {
            return found;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "nothing happened within {limit:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The rows the fixture's short jobs write in all.
const SHORT_FILL_TOTAL: i64 = 400;

/// Runs in real time: the slice is a time the guest measures with its own
/// clock, so only a job that spends it shows how long a call waits. The test
/// ends after the few chunks it needs to see.
#[test]
fn a_lane_call_during_a_job_waits_for_one_slice_and_the_pause_at_most() {
    // The job's slice is 100 ms and its pause 50 ms, and a call that
    // arrives during a chunk waits for that chunk. The margin stands for a
    // host under load, which the debug build of this test is.
    let bound = std::time::Duration::from_millis(100 + 50 + 250);
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    Gadget::settings_action(&bridge, "start", None).expect("the job starts");

    let mut longest = std::time::Duration::ZERO;
    let (mut rows, _) = fill_state(tmp.path());
    let mut chunks_during_the_pings = 0;
    wait_for(std::time::Duration::from_secs(30), || {
        let began = std::time::Instant::now();
        Gadget::settings_action(&bridge, "ping", None).expect("the ping runs");
        longest = longest.max(began.elapsed());
        let (now, phase) = fill_state(tmp.path());
        assert_eq!(phase.as_deref(), Some("running"), "after {now} rows");
        chunks_during_the_pings += usize::from(now != rows);
        rows = now;
        (chunks_during_the_pings == 3).then_some(())
    });

    assert!(
        longest <= bound,
        "a ping waited {longest:?}, more than {bound:?}"
    );
    bridge.disable();
}

#[test]
fn a_cancelled_job_cleans_up_what_it_wrote() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    Gadget::settings_action(&bridge, "start", None).expect("the job starts");
    assert_eq!(fill_state(tmp.path()).1.as_deref(), Some("running"));

    Gadget::settings_action(&bridge, "cancel", None).expect("the cancel reaches the job");

    let (numbers, phase) = wait_for(std::time::Duration::from_secs(30), || {
        let state = fill_state(tmp.path());
        (state.1.as_deref() == Some("ended")).then_some(state)
    });
    assert_eq!((numbers, phase.as_deref()), (0, Some("ended")));
    bridge.disable();
}

/// Turns the gadget of a cut short job on again and expects that the job
/// ends with every row written once.
fn assert_the_job_resumes_and_ends(bridge: &WasmGadgetBridge, app_data: &std::path::Path) {
    bridge.enable().expect("the fixture enables again");

    let (numbers, phase) = wait_for(std::time::Duration::from_secs(30), || {
        let state = fill_state(app_data);
        (state.1.as_deref() == Some("done")).then_some(state)
    });
    assert_eq!(
        (numbers, phase.as_deref()),
        (SHORT_FILL_TOTAL, Some("done")),
        "the resume neither lost nor doubled a row"
    );
    bridge.disable();
}

#[test]
fn a_job_the_gadget_was_turned_off_in_continues_when_it_is_turned_on() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    // The first chunk runs within the action, and the next one is an hour
    // away.
    Gadget::settings_action(&bridge, "start-paused", None).expect("the job starts");
    let (before, _) = fill_state(tmp.path());
    assert!(
        before > 0 && before < SHORT_FILL_TOTAL,
        "{before} rows after the first chunk"
    );

    bridge.disable();

    assert_eq!(
        fill_state(tmp.path()),
        (before, Some("running".to_owned())),
        "the row says the job was cut"
    );
    assert_the_job_resumes_and_ends(&bridge, tmp.path());
}

#[test]
fn a_turn_off_during_a_chunk_keeps_the_chunks_before_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    // The second chunk never returns, so waiting for it only takes time.
    let bridge = bridge.with_teardown_times(
        std::time::Duration::from_millis(20),
        std::time::Duration::from_secs(5),
    );
    Gadget::settings_action(&bridge, "start-hanging", None).expect("the job starts");
    let (before, _) = fill_state(tmp.path());
    assert!(
        before > 0 && before < SHORT_FILL_TOTAL,
        "{before} rows after the first chunk"
    );
    wait_for(std::time::Duration::from_secs(10), || {
        (!writer_lock_is_free(tmp.path())).then_some(())
    });

    bridge.disable();

    assert_eq!(
        fill_state(tmp.path()),
        (before, Some("running".to_owned())),
        "the cut chunk is rolled back"
    );
    assert_the_job_resumes_and_ends(&bridge, tmp.path());
}

// =========================================================
// The database opens with the instance
// =========================================================

#[test]
fn the_database_opens_when_the_gadget_starts_and_closes_when_it_stops() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    let database = tmp.path().join("storage.sqlite3");
    assert!(!database.exists(), "a gadget that is off opens nothing");

    bridge.enable().expect("the fixture enables");
    assert!(database.exists(), "the start opened {}", database.display());
    let instance = bridge.current_instance().expect("the gadget runs");
    assert_eq!(begin_and_count(&bridge).1, "0", "the migration ran");
    let connection = instance.with_state_mut(|state| {
        Arc::downgrade(
            state
                .sql_storage
                .as_ref()
                .expect("the instance's connection"),
        )
    });
    bridge.disable();

    assert!(
        connection.upgrade().is_none(),
        "the connection outlived its instance"
    );
}

#[test]
fn each_start_opens_a_connection_of_its_own() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    let connection_of = |bridge: &WasmGadgetBridge| {
        bridge
            .current_instance()
            .expect("the gadget runs")
            .with_state_mut(|state| {
                Arc::clone(
                    state
                        .sql_storage
                        .as_ref()
                        .expect("the instance's connection"),
                )
            })
    };

    bridge.enable().expect("the fixture enables");
    let first = connection_of(&bridge);
    bridge.disable();
    bridge.enable().expect("the fixture enables again");
    let second = connection_of(&bridge);
    bridge.disable();

    assert!(!Arc::ptr_eq(&first, &second));
}

#[test]
fn a_start_whose_database_cannot_be_opened_fails_and_names_the_database() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let sql_folder = tmp.path().join("sql");
    std::fs::write(&sql_folder, b"a file where the folder belongs")
        .expect("block the database folder");
    let (bridge, _collector) = sql_transaction_bridge(&sql_folder);

    let error = bridge.enable().expect_err("the database cannot be opened");

    let message = format!("{error:#}");
    assert!(
        message.starts_with("open the gadget's database: "),
        "{message}"
    );
    assert!(!bridge.instance_is_some(), "no instance was built");
}

#[test]
fn a_start_whose_component_cannot_be_instantiated_leaves_the_database_closed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    // No component fits into one byte, so the instantiation fails, after the
    // database was opened.
    let runtime = WasmRuntime::with_limits(
        crate::runtime::Compiler::InProcess,
        crate::runtime::limits::GuestLimits {
            memory_bytes: 1,
            ..Default::default()
        },
    )
    .expect("runtime construction succeeds");
    let migration = std::fs::read_to_string(
        std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget/migrations/001_init.sql"),
    )
    .expect("read the migration");
    let (bridge, _collector) = sql_transaction_bridge_on(
        runtime,
        tmp.path(),
        migration,
        std::time::Duration::from_secs(10),
    );

    let error = bridge.enable().expect_err("the component does not fit");

    let message = format!("{error:#}");
    assert!(message.contains("instantiate WASM gadget"), "{message}");
    assert!(
        tmp.path().join("storage.sqlite3").exists(),
        "the start opened it"
    );
    // SQLite removes its log when the last connection closes.
    assert!(
        !tmp.path().join("storage.sqlite3-wal").exists(),
        "a connection to the database is left open"
    );
    let cap = bridge.slot.caps.sql_storage.as_ref().expect("the cap");
    cap.open().expect("the database opens again");
}

#[test]
fn a_start_whose_migration_never_ends_fails_with_the_time_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = sql_transaction_bridge_migrating(
        tmp.path(),
        "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
            .to_owned(),
        std::time::Duration::from_millis(200),
    );

    let error = bridge.enable().expect_err("the migration never ends");

    let message = format!("{error:#}");
    assert!(
        message.starts_with("open the gadget's database: "),
        "{message}"
    );
    assert!(
        message.contains("ran past the call's time limit"),
        "{message}"
    );
    assert!(!bridge.instance_is_some(), "no instance was built");
    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.enable")
        .map(|record| (record.level, record.message.clone()))
        .collect();
    assert_eq!(records, [(Level::Error, message)]);
}

/// The SQL transaction fixture whose one migration never ends and may
/// run for 10 seconds, with `cut` run right before the migrations
/// start, after the start's own look at the abort flag.
fn bridge_whose_migrations_are_cut_by(
    app_data: &std::path::Path,
    cut: fn(&WasmGadgetBridge),
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let (bridge, collector) = sql_transaction_bridge_migrating(
        app_data,
        "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
            .to_owned(),
        std::time::Duration::from_secs(10),
    );
    let (bridge, probe) = probed(bridge);
    *probe.before_database.lock().expect("not poisoned") = Some(Box::new(cut));
    let bridge = Arc::new(bridge);
    let (sender, answer) = std::sync::mpsc::channel();
    let starting = Arc::clone(&bridge);
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(Gadget::enable(&*starting)),
            "the test gave up waiting and dropped the receiver",
        );
    });
    (bridge, collector, answer)
}

/// Expects the start to end within three seconds, far short of the
/// migrations' ten, as cut, with nothing left of it and no error record.
fn assert_migrations_were_cut(
    bridge: &WasmGadgetBridge,
    collector: &torchsnap_base::console::Collector,
    answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let started = answer
        .recv_timeout(std::time::Duration::from_secs(3))
        .expect("the migrations ran on to their limit");
    let error = started.expect_err("a cut start does not enable the gadget");
    assert_eq!(
        format!("{error:#}"),
        "the gadget was turned off while it started"
    );
    assert_start_undone(bridge);
    assert!(
        !collector
            .records()
            .iter()
            .any(|record| record.target == "gadget.enable" && record.level == Level::Error),
        "{:#?}",
        collector.records()
    );
}

#[test]
fn a_switch_that_goes_off_while_its_migrations_run_cuts_them() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, answer) =
        bridge_whose_migrations_are_cut_by(tmp.path(), Gadget::abort_start);

    assert_migrations_were_cut(&bridge, &collector, &answer);
}

#[test]
fn a_quit_cuts_a_start_while_its_migrations_run() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, answer) =
        bridge_whose_migrations_are_cut_by(tmp.path(), Gadget::begin_shutdown);

    assert_migrations_were_cut(&bridge, &collector, &answer);
}

/// A start that was cut before its database opened opens none: the
/// migrations of a gadget the user no longer wants do not run.
#[test]
fn a_switch_that_goes_off_before_the_database_opens_opens_none() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

    let error = Gadget::enable(&bridge).expect_err("the start was cut before it began");

    assert_eq!(
        format!("{error:#}"),
        "the gadget was turned off while it started"
    );
    assert!(
        !tmp.path().join("storage.sqlite3").exists(),
        "the database was opened"
    );
}

/// One row of a statement without a loop, so SQLite never looks at
/// its progress handler or an interrupt while it runs: `terms` calls
/// of about 10 ms each, `randomblob` keeping SQLite from computing one
/// call for all of them.
fn loop_free_statement(terms: usize) -> String {
    format!(
        "SELECT {}",
        vec!["length(upper(hex(randomblob(4000000))))"; terms].join(" + ")
    )
}

/// A statement that runs past its call's limit is given up when the
/// limit and a short grace have passed, and the call ends with a trap
/// that names the limit, whatever the statement does meanwhile. The
/// gadget is turned off like one whose call ran past its limit.
#[test]
fn a_statement_past_its_call_s_limit_ends_the_call_near_the_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let runtime = WasmRuntime::with_limits(
        crate::runtime::Compiler::InProcess,
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(300),
            long: std::time::Duration::from_millis(300),
            ..Default::default()
        },
    )
    .expect("runtime construction succeeds");
    let migration = std::fs::read_to_string(
        std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget/migrations/001_init.sql"),
    )
    .expect("read the migration");
    let (bridge, _collector) = sql_transaction_bridge_on(
        runtime,
        tmp.path(),
        migration,
        std::time::Duration::from_secs(10),
    );
    bridge.enable().expect("the fixture enables");
    let instance = bridge.current_instance().expect("the gadget runs");
    let started = std::time::Instant::now();

    // The call is given up at its 300 ms limit plus the grace, and the
    // statement runs on after that, unwaited for. 120 terms take about
    // 1.2 s on an M4 Pro, twice the moment of the give-up.
    let answer = bridge.guest_result(&instance, instance.probe("run", &loop_free_statement(120)));

    let elapsed = started.elapsed();
    let error = answer.expect_err("the call traps");
    assert!(
        elapsed < std::time::Duration::from_millis(1500),
        "the call ended after {elapsed:?}, not near its 300 ms"
    );
    assert!(
        format!("{error:#}").contains("ran longer than its time limit of 300 ms"),
        "{error:#}"
    );
    assert!(
        !bridge.instance_is_some(),
        "the gadget whose statement was given up is turned off"
    );
}

/// A row of nine values of 16 MB each needs more than the 128 MiB a
/// gadget's connection may hold, so SQLite runs out of memory building
/// it, and the gadget is turned off like one past its memory limit.
#[test]
fn a_gadget_whose_statement_needs_more_than_its_memory_is_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");
    let instance = bridge.current_instance().expect("the gadget runs");
    let wide_row = format!("SELECT {}", ["hex(zeroblob(8000000))"; 9].join(", "));

    let answer = bridge.guest_result(&instance, instance.probe("run", &wide_row));

    let error = answer.expect_err("the call traps");
    assert!(
        format!("{error:#}")
            .contains("needed more than the 128 MiB of memory its database may use"),
        "{error:#}"
    );
    assert!(
        !bridge.instance_is_some(),
        "the gadget past its memory is turned off"
    );
}

/// Construct a WASM bridge with a `[storage.sql]` block
/// declared in its manifest. `source_root` is where the
/// gadget files are written (typically a tempdir owned
/// by the caller so the on-disk layout can be inspected
/// before cleanup). The single migration creates a
/// trivial `probe` table; tests do not care about the
/// contents, only that the path is correct.
fn bridge_with_sql(
    gadget_id: &str,
    source_root: &std::path::Path,
    app_data_dir: &std::path::Path,
) -> anyhow::Result<WasmGadgetBridge> {
    let gadget_dir = source_root.join(gadget_id);
    std::fs::create_dir_all(gadget_dir.join("migrations")).expect("mkdir");

    let wasm_src = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
    std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

    std::fs::write(
        gadget_dir.join("migrations/001_init.sql"),
        "CREATE TABLE IF NOT EXISTS probe (id INTEGER PRIMARY KEY);",
    )
    .expect("write migration");
    std::fs::write(
        gadget_dir.join("manifest.toml"),
        format!(
            r#"
[gadget]
id = "{gadget_id}"
name = "SQL Gadget"
description = "gadget with sql config"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.19"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#
        ),
    )
    .expect("write manifest");

    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, quiet_console()),
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
}

/// The host-managed storage path must follow the
/// `gadget-home/<id>/sql/storage.sqlite3` layout.
/// This is a structural guarantee for both gadget
/// authors (who reason about where their data lives)
/// and the uninstall flow (which deletes the
/// `gadget-home/<id>/` subtree to clean up).
#[test]
fn sql_config_uses_gadget_home_layout() {
    let source_root = tempfile::tempdir().expect("source tempdir");
    let app_data = tempfile::tempdir().expect("app data tempdir");
    let bridge =
        bridge_with_sql("layout-gadget", source_root.path(), app_data.path()).expect("bridge");

    match bridge.sql_config_for_tests() {
        SqlConfig::Configured { db_path, .. } => {
            let expected = app_data
                .path()
                .join("gadget-home")
                .join("layout-gadget")
                .join("sql")
                .join("storage.sqlite3");
            assert_eq!(db_path, &expected);
        }
        SqlConfig::None => panic!("expected SqlConfig::Configured"),
    }
}

/// Gadget IDs that share a textual prefix (e.g. `foo` vs
/// `foo-bar`) must land in separate directories. A bug
/// that used the ID as a flat filename prefix instead of
/// a directory segment would let `foo-bar` stomp on
/// `foo`'s storage.
#[test]
fn sql_config_path_isolated_by_gadget_id() {
    let short_root = tempfile::tempdir().expect("short source tempdir");
    let long_root = tempfile::tempdir().expect("long source tempdir");
    let app_data = tempfile::tempdir().expect("app data tempdir");
    let short = bridge_with_sql("foo", short_root.path(), app_data.path()).expect("short bridge");
    let long = bridge_with_sql("foo-bar", long_root.path(), app_data.path()).expect("long bridge");

    let (SqlConfig::Configured { db_path: short, .. }, SqlConfig::Configured { db_path: long, .. }) =
        (short.sql_config_for_tests(), long.sql_config_for_tests())
    else {
        panic!("both bridges must have SqlConfig::Configured");
    };

    assert_ne!(short, long);
    // Directory containment also differs — the `foo`
    // tree must not contain anything from `foo-bar`.
    let short_root = short.parent().and_then(|p| p.parent()).expect("foo root");
    let long_root = long
        .parent()
        .and_then(|p| p.parent())
        .expect("foo-bar root");
    assert_ne!(short_root, long_root);
}

/// A gadget with no `[storage.sql]` block must not cause
/// any `gadget-home/` directory to be created: the bridge
/// constructor is a no-op for storage in that case.
#[test]
fn no_sql_config_creates_no_directory() {
    let app_data = tempfile::tempdir().expect("app data tempdir");
    let _bridge = test_bridge("minimal-gadget", app_data.path()).expect("bridge construction");

    let gadget_home = app_data.path().join("gadget-home");
    assert!(
        !gadget_home.exists(),
        "gadget-home/ must not be created for a gadget without [storage.sql]"
    );
}

// =========================================================
// The database of an instance
// =========================================================

#[test]
fn sql_config_applied_on_each_instance() {
    // Each fresh instance must be able to open its SQL
    // storage — proof that `start_instance` re-applied
    // the cached config onto the new `GadgetState`
    // (which would otherwise default to `SqlConfig::None`).
    let tmp = tempfile::tempdir().expect("tempdir");
    let gadget_dir = tmp.path().join("sql-gadget");
    std::fs::create_dir_all(gadget_dir.join("migrations")).expect("mkdir");

    let wasm_src = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
    std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

    std::fs::write(
        gadget_dir.join("migrations/001_init.sql"),
        "CREATE TABLE IF NOT EXISTS probe (id INTEGER PRIMARY KEY);",
    )
    .expect("write migration");
    std::fs::write(
        gadget_dir.join("manifest.toml"),
        r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "gadget with sql config"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.19"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#,
    )
    .expect("write manifest");

    let app_data = tempfile::tempdir().expect("app data tempdir");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    let gadget_id = manifest.gadget.id.as_str();

    // Build caps with actual SQL storage from the source.
    let mut migration_contents = Vec::new();
    if let Some(sql_def) = manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
        for path in &sql_def.migrations {
            let bytes = source.read_file(path).expect("read migration");
            migration_contents.push(String::from_utf8(bytes).expect("utf8"));
        }
    }
    let db_path = app_data
        .path()
        .join("gadget-home")
        .join(gadget_id)
        .join("sql")
        .join("storage.sqlite3");
    let caps = test_caps_with_sql(Some(Arc::new(
        torchsnap_gadget_services::caps::SqlStorageCap::new(
            db_path,
            migration_contents,
            std::time::Duration::from_secs(10),
        ),
    )));

    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, quiet_console()),
        source,
        app_data.path(),
        compile_cache,
        caps,
    )
    .expect("bridge construction");

    assert!(matches!(
        bridge.sql_config_for_tests(),
        SqlConfig::Configured { .. }
    ));

    // Two instantiations across an explicit teardown
    // exercise that the bridge retains the SQL config
    // and can build working caps for each.
    let first = bridge.start_instance().expect("first start");
    assert!(
        build_test_caps(&bridge).sql_storage.is_some(),
        "first caps should have SQL storage"
    );
    first.clear_caps();
    drop(first);
    let _ = bridge.take_instance();

    let second = bridge.start_instance().expect("second start");
    let caps = build_test_caps(&bridge);
    assert!(
        caps.sql_storage.is_some(),
        "second caps should have SQL storage"
    );
    drop(caps);
    drop(second);
}
