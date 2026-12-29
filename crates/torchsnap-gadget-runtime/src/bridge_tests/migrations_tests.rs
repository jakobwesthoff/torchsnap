// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Migrations that run long, and the host's notes about slow work.

use super::super::*;
use super::support::*;
use crate::runtime::WasmRuntime;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;

// =========================================================
// Records while the migrations run
// =========================================================

/// Timers a test fires by hand, oldest first.
#[derive(Default)]
struct HandTimers {
    jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

impl super::super::super::runtime::lane::Timers for HandTimers {
    fn after(
        &self,
        _delay: std::time::Duration,
        job: Box<dyn FnOnce() + Send>,
    ) -> super::super::super::runtime::lane::TimerCancel {
        self.jobs.lock().expect("not poisoned").push(job);
        super::super::super::runtime::lane::TimerCancel::none()
    }
}

impl HandTimers {
    /// Fires the oldest armed timer. `false` when none is armed.
    fn fire(&self) -> bool {
        let job = {
            let mut jobs = self.jobs.lock().expect("not poisoned");
            if jobs.is_empty() {
                return false;
            }
            jobs.remove(0)
        };
        job();
        true
    }
}

/// A gadget whose database runs `migrations` within `limit` on its start,
/// and whose migration records run on hand timers. `during` runs right
/// before the migrations, with the timers and the start's cut flag.
fn migrating_bridge(
    tmp: &std::path::Path,
    migrations: Vec<String>,
    limit: std::time::Duration,
    during: impl FnOnce(&HandTimers, &AtomicBool) + Send + 'static,
) -> (
    WasmGadgetBridge,
    torchsnap_base::console::Collector,
    Arc<HandTimers>,
) {
    let storage = Arc::new(torchsnap_gadget_services::caps::SqlStorageCap::new(
        tmp.join("storage.sqlite3"),
        migrations,
        limit,
    ));
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("lifecycle-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let timers = Arc::new(HandTimers::default());
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp,
        compile_cache,
        test_caps_with_sql(Some(Arc::clone(&storage))),
    )
    .expect("bridge construction")
    .with_migration_timers(Arc::clone(&timers) as _);
    let (bridge, probe) = probed(bridge);
    let hand = Arc::clone(&timers);
    let cut = Arc::clone(&bridge.slot.abort_requested);
    let during = Mutex::new(Some(during));
    *probe.before_database.lock().expect("not poisoned") = Some(Box::new(move |_| {
        if let Some(during) = during.lock().expect("not poisoned").take() {
            during(&hand, &cut);
        }
    }));
    (bridge, collector, timers)
}

/// The records of the database's open, as level and message.
fn migration_records(collector: &torchsnap_base::console::Collector) -> Vec<(Level, String)> {
    collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.cap.sql"
                && (record.message.contains("migrations") || record.message.contains("database"))
        })
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

fn one_table() -> Vec<String> {
    vec!["CREATE TABLE notes (text TEXT);".to_owned()]
}

#[test]
fn migrations_that_run_long_write_a_record_and_one_when_the_database_opened() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| assert!(timers.fire(), "a record is armed"),
    );

    Gadget::enable(&bridge).expect("enables");

    let records = migration_records(&collector);
    assert_eq!(records.len(), 3, "{records:?}");
    assert_eq!(records[0].0, Level::Info);
    assert!(
        records[0].1.contains("migrations have run for"),
        "{records:?}"
    );
    assert_eq!(records[1].0, Level::Info);
    assert!(records[1].1.starts_with("Migrated "), "{records:?}");
    assert_eq!(records[2].0, Level::Info);
    assert!(records[2].1.contains("opened after"), "{records:?}");
    assert_eq!(
        migration_threads(&collector),
        vec![["migration:lifecycle-only-gadget"]; 3]
    );
    bridge.disable();
}

/// The threads of each record of the database's open.
fn migration_threads(collector: &torchsnap_base::console::Collector) -> Vec<Vec<String>> {
    collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.cap.sql"
                && (record.message.contains("migrations") || record.message.contains("database"))
        })
        .map(|record| record.threads.iter().map(ToString::to_string).collect())
        .collect()
}

#[test]
fn an_open_that_migrated_writes_one_record_in_the_gadgets_migration_thread() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |_timers, _cut| {},
    );

    Gadget::enable(&bridge).expect("enables");

    assert_eq!(
        migration_records(&collector),
        [(
            Level::Info,
            "Migrated the database of Lifecycle-only Test Gadget from version 0 to 1".to_owned()
        )]
    );
    assert_eq!(
        migration_threads(&collector),
        [["migration:lifecycle-only-gadget"]]
    );

    bridge.disable();
    Gadget::enable(&bridge).expect("enables again");
    assert_eq!(
        migration_records(&collector).len(),
        1,
        "nothing was left to migrate"
    );
    bridge.disable();
}

/// The open of the database is one operation, so the notes about its
/// migrations and the record of its end are found together under one id.
#[test]
fn the_migration_notes_and_the_end_of_the_open_share_one_operation() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| assert!(timers.fire(), "a record is armed"),
    );

    Gadget::enable(&bridge).expect("enables");

    let notes: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.cap.sql"
                && (record.message.contains("migrations") || record.message.contains("database"))
        })
        .collect();
    assert_eq!(notes.len(), 3, "{notes:?}");
    let open = record_saying(&collector, "gadget.database", "database");
    assert!(open.op.is_some(), "an enabled console numbers the open");
    assert_eq!(notes[0].op, open.op);
    assert_eq!(notes[1].op, open.op);
    assert_eq!(notes[2].op, open.op);
    bridge.disable();
}

/// A turn-off cuts the open: its closing note and the end of the operation
/// still belong together.
#[test]
fn the_note_of_a_cut_open_joins_the_operation_of_the_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, cut| {
            assert!(timers.fire(), "a record is armed");
            cut.store(true, Ordering::SeqCst);
        },
    );

    Gadget::enable(&bridge).expect_err("the start was cut");

    let open = record_saying(&collector, "gadget.database", "database");
    let closing = record_saying(&collector, "gadget.cap.sql", "Stopped the migrations");
    assert!(open.op.is_some());
    assert_eq!(closing.op, open.op);
}

#[test]
fn migrations_that_run_on_write_a_record_each_time_and_one_at_the_end() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| {
            assert!(timers.fire(), "the first record is armed");
            assert!(timers.fire(), "the first record armed the next");
        },
    );

    Gadget::enable(&bridge).expect("enables");

    let messages: Vec<String> = migration_records(&collector)
        .into_iter()
        .map(|(_, message)| message)
        .collect();
    assert_eq!(messages.len(), 4, "{messages:?}");
    for note in &messages[..2] {
        assert!(note.contains("migrations have run for"), "{messages:?}");
    }
    assert!(messages[2].starts_with("Migrated "), "{messages:?}");
    assert!(messages[3].contains("opened after"), "{messages:?}");
    bridge.disable();
}

#[test]
fn migrations_that_end_in_time_write_only_their_record_even_when_a_timer_fires_late() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |_timers, _cut| {},
    );

    Gadget::enable(&bridge).expect("enables");
    assert!(timers.fire(), "the first record stayed armed");

    let messages: Vec<String> = migration_records(&collector)
        .into_iter()
        .map(|(_, message)| message)
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].starts_with("Migrated "), "{messages:?}");
    bridge.disable();
}

#[test]
fn migrations_cut_by_a_turn_off_close_with_an_info_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, cut| {
            assert!(timers.fire(), "a record is armed");
            cut.store(true, Ordering::SeqCst);
        },
    );

    Gadget::enable(&bridge).expect_err("the start was cut");

    let records = migration_records(&collector);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[1].0, Level::Info);
    assert!(
        records[1].1.contains("Stopped the migrations"),
        "{records:?}"
    );
}

/// An open that unwinds ends its records too: the armed timer may not
/// write "still running" records for an open that is gone.
#[test]
fn migrations_that_panic_leave_no_record_armed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| {
            assert!(timers.fire(), "a record is armed");
            panic!("the open fails in host code");
        },
    );

    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(|| Gadget::enable(&bridge))
    }));
    assert!(unwound.is_err(), "the open unwound");
    let before = migration_records(&collector).len();
    timers.fire();

    assert_eq!(
        migration_records(&collector).len(),
        before,
        "no record after the open is gone"
    );
}

#[test]
fn migrations_past_their_limit_close_with_a_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        vec![
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                .to_owned(),
        ],
        std::time::Duration::from_millis(200),
        |timers, _cut| assert!(timers.fire(), "a record is armed"),
    );

    Gadget::enable(&bridge).expect_err("the migration never ends");

    let records = migration_records(&collector);
    let closing = records.last().expect("a closing record");
    assert_eq!(closing.0, Level::Warn, "{records:?}");
    assert!(closing.1.contains("failed after"), "{records:?}");
    assert_eq!(
        migration_threads(&collector),
        vec![["migration:lifecycle-only-gadget"]; records.len()]
    );
}

/// The bounds fixture under `limits`, enabled, whose host notes go to
/// the returned notes.
fn noted_bridge(
    tmp: &std::path::Path,
    limits: crate::runtime::limits::GuestLimits,
) -> (
    Arc<WasmGadgetBridge>,
    Arc<torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore>,
) {
    let (bridge, collector, _causes) = cutting_bridge_under(
        tmp,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
    );
    let notes =
        Arc::new(torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore::default());
    Gadget::set_host_notes(
        &*bridge,
        torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
            &gid("bounds-gadget"),
            Arc::clone(&notes),
            collector.log(),
        ),
    );
    (bridge, notes)
}

fn slow_note_of(
    notes: &torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore,
) -> Option<String> {
    torchsnap_gadget_services::host_api::gadget_status::notes_of(
        notes,
        &torchsnap_gadget_manifest::test_support::gid("bounds-gadget"),
    )
    .into_iter()
    .find(|(kind, _)| {
        *kind == torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall
    })
    .map(|(_, text)| text)
}

#[test]
fn a_slow_call_of_a_running_gadget_shows_on_its_card_until_it_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, notes) = noted_bridge(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_secs(5),
            quick_slow: std::time::Duration::from_millis(20),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );
    let searching = Arc::clone(&bridge);
    let search = std::thread::spawn(move || {
        searching.search("sleep-300ms", None, SearchOrder::of_a_first_search())
    });

    let since = std::time::Instant::now();
    let shown = loop {
        if let Some(text) = slow_note_of(&notes) {
            break text;
        }
        assert!(!search.is_finished(), "the call ended without a note");
        assert!(
            since.elapsed() < std::time::Duration::from_secs(10),
            "no note"
        );
        std::thread::yield_now();
    };
    search.join().expect("the search ends");

    assert!(
        shown.starts_with("Its search has run for more than 20 ms."),
        "{shown}"
    );
    assert_eq!(slow_note_of(&notes), None, "the call is over");
    bridge.disable();
}

#[test]
fn a_crash_at_the_backstop_leaves_no_slow_note() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, notes) = noted_bridge(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(300),
            quick_slow: std::time::Duration::from_millis(20),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );

    assert!(
        bridge
            .search("loop", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(!bridge.instance_is_some(), "the loop crashed the gadget");
    assert_eq!(slow_note_of(&notes), None);
}

#[test]
fn the_host_notes_handle_reaches_the_gadgets_sql_storage() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let storage = Arc::new(torchsnap_gadget_services::caps::SqlStorageCap::new(
        tmp.path().join("storage.sqlite3"),
        Vec::new(),
        std::time::Duration::from_secs(10),
    ));
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("lifecycle-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        tmp.path(),
        compile_cache,
        test_caps_with_sql(Some(Arc::clone(&storage))),
    )
    .expect("bridge construction");
    assert!(bridge.host_notes().is_none());
    assert!(storage.host_notes().is_none());

    let notes =
        Arc::new(torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore::default());
    Gadget::set_host_notes(
        &bridge,
        torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
            &gid("lifecycle-only-gadget"),
            Arc::clone(&notes),
            torchsnap_base::console::Collector::new(true).log(),
        ),
    );
    storage
        .host_notes()
        .expect("the storage has the handle")
        .set(
            torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SqlWorker,
            "A worker runs on",
        );
    bridge.host_notes().expect("the bridge has the handle").set(
        torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall,
        "Its calls are slow",
    );
    let kept = torchsnap_gadget_services::host_api::gadget_status::notes_of(
        &notes,
        &gid("lifecycle-only-gadget"),
    );
    assert_eq!(kept.len(), 2);
}
