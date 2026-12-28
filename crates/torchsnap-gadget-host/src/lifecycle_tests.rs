// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::Duration;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

/// How long a test waits at a gate before it fails instead of
/// hanging the whole test binary.
const GATE_TIMEOUT: Duration = Duration::from_secs(10);

use super::*;
use torchsnap_base::console::Collector;
use torchsnap_gadget_services::host_api::commands::types::NativeOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::ErasedSearch;
use torchsnap_gadget_services::host_api::gadget_status::HostNoteKind;
use torchsnap_gadget_services::host_api::gadget_status::notes_of;

/// A pool of its own, so that a test never shares places or hung decodes
/// with a test running at the same time.
fn idle_pool() -> torchsnap_gadget_services::images::image_pool::ImagePool {
    torchsnap_gadget_services::images::image_pool::ImagePool::new(
        torchsnap_gadget_services::images::image_pool::IMAGE_DECODE_THREADS,
    )
}

/// A gadget whose `enable()` fails with `enable_error` when set,
/// as a native gadget does, or, with `own_message`, as the WASM
/// bridge reports a guest's `Err`. With a gate, `enable()` first
/// announces that it started and then waits until the test
/// releases it.
struct TestGadget {
    enable_error: Mutex<Option<String>>,
    own_message: bool,
    gate: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
    enables: AtomicUsize,
    disables: AtomicUsize,
}

impl TestGadget {
    fn new() -> Self {
        Self {
            enable_error: Mutex::new(None),
            own_message: false,
            gate: None,
            enables: AtomicUsize::new(0),
            disables: AtomicUsize::new(0),
        }
    }

    fn failing(reason: &str) -> Self {
        let gadget = Self::new();
        gadget.fail_with(Some(reason));
        gadget
    }

    fn failing_in_its_own_words(reason: &str) -> Self {
        let mut gadget = Self::failing(reason);
        gadget.own_message = true;
        gadget
    }

    fn fail_with(&self, reason: Option<&str>) {
        *self.enable_error.lock().expect("not poisoned") = reason.map(str::to_string);
    }

    /// Returns the receiver that reports "enable started" and the
    /// sender that lets `enable()` finish.
    fn gated(mut self) -> (Self, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        self.gate = Some((started_tx, Mutex::new(release_rx)));
        (self, started_rx, release_tx)
    }
}

impl ErasedSearch for TestGadget {
    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for TestGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("broken"));
        &ID
    }

    fn enable(&self) -> anyhow::Result<()> {
        self.enables.fetch_add(1, Ordering::SeqCst);
        if let Some((started, release)) = &self.gate {
            started.send(()).expect("test waits for the start");
            release
                .lock()
                .expect("not poisoned")
                .recv_timeout(GATE_TIMEOUT)
                .expect("the test did not release the gated enable within 10 s");
        }
        match self.enable_error.lock().expect("not poisoned").clone() {
            Some(reason) if self.own_message => {
                Err(anyhow::Error::new(GadgetMessage(reason))
                    .context("gadget enable() returned error"))
            }
            Some(reason) => Err(anyhow::anyhow!(reason).context("start the gadget")),
            None => Ok(()),
        }
    }

    fn disable(&self) {
        self.disables.fetch_add(1, Ordering::SeqCst);
    }
}

fn failure_of(failures: &EnableFailures) -> Option<String> {
    failures.snapshot().get("broken").cloned()
}

// -----------------------------------------------------
// enable_gadget
// -----------------------------------------------------

#[test]
fn a_failed_enable_is_logged_at_its_gadget() {
    let gadget = TestGadget::failing("no clipboard");
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();

    let records = torchsnap_test_support::log_capture::capture(|| {
        enable_gadget(&gadget, &active, &failures);
    });

    let [record] = records.as_slice() else {
        panic!("one record expected: {records:?}");
    };
    assert_eq!(record.level, log::Level::Error);
    assert_eq!(
        record.message,
        "gadget broken: enable failed: start the gadget: no clipboard"
    );
    assert_eq!(record.gadget.as_deref(), Some("broken"));
}

#[test]
fn the_gadgets_own_message_is_recorded_without_the_bridge_prefix() {
    let gadget = TestGadget::failing_in_its_own_words("Amphetamine is not installed");
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();

    enable_gadget(&gadget, &active, &failures);

    assert_eq!(
        failure_of(&failures).as_deref(),
        Some("Amphetamine is not installed")
    );
}

#[test]
fn a_failed_enable_deactivates_the_gadget_and_records_the_reason() {
    let gadget = TestGadget::failing("no clipboard");
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();

    let failed = enable_gadget(&gadget, &active, &failures);

    assert!(failed);
    assert!(!active.load(Ordering::SeqCst));
    assert_eq!(
        failures.snapshot(),
        BTreeMap::from([(gid("broken"), "start the gadget: no clipboard".to_string())])
    );
}

#[test]
fn a_successful_enable_clears_an_earlier_failure() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    failures.record(&gid("broken"), "earlier".into());

    let failed = enable_gadget(&gadget, &active, &failures);

    assert!(!failed);
    assert!(active.load(Ordering::SeqCst));
    assert_eq!(failure_of(&failures), None);
}

#[test]
fn a_retry_clears_the_failure_while_enable_runs() {
    let (gadget, started, release) = TestGadget::failing("no clipboard").gated();
    let gadget = Arc::new(gadget);
    let active = Arc::new(AtomicBool::new(true));
    let failures = Arc::new(EnableFailures::default());
    failures.record(&gid("broken"), "earlier".into());

    let worker = {
        let (gadget, active, failures) = (
            Arc::clone(&gadget),
            Arc::clone(&active),
            Arc::clone(&failures),
        );
        std::thread::spawn(move || enable_gadget(&*gadget, &active, &failures))
    };
    started
        .recv_timeout(GATE_TIMEOUT)
        .expect("the gated enable did not start within 10 s");
    let while_running = failure_of(&failures);
    release.send(()).expect("enable waits");
    worker.join().expect("enable finishes");

    assert_eq!(while_running, None);
    assert_eq!(
        failure_of(&failures).as_deref(),
        Some("start the gadget: no clipboard")
    );
}

#[test]
fn turning_a_gadget_off_while_its_enable_fails_records_nothing() {
    let (gadget, started, release) = TestGadget::failing("no clipboard").gated();
    let gadget = Arc::new(gadget);
    let active = Arc::new(AtomicBool::new(true));
    let failures = Arc::new(EnableFailures::default());

    let worker = {
        let (gadget, active, failures) = (
            Arc::clone(&gadget),
            Arc::clone(&active),
            Arc::clone(&failures),
        );
        std::thread::spawn(move || enable_gadget(&*gadget, &active, &failures))
    };
    started
        .recv_timeout(GATE_TIMEOUT)
        .expect("the gated enable did not start within 10 s");
    apply_enabled_setting(
        &*gadget,
        &active,
        &AtomicBool::new(false),
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        false,
    );
    release.send(()).expect("enable waits");
    let failed = worker.join().expect("enable finishes");

    assert!(failed);
    assert!(!active.load(Ordering::SeqCst));
    assert_eq!(failure_of(&failures), None);
}

// -----------------------------------------------------
// apply_enabled_setting
// -----------------------------------------------------

#[test]
fn turning_a_failed_gadget_off_clears_the_failure_without_disable() {
    let gadget = TestGadget::failing("no clipboard");
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(false);
    enable_gadget(&gadget, &active, &failures);

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        false,
    );

    assert_eq!(failure_of(&failures), None);
    assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
}

#[test]
fn turning_a_gadget_on_gives_it_the_picture_places_its_hung_decodes_held() {
    use torchsnap_gadget_services::images::image_pool::{DecodeSource, PoolRefused};
    let gadget = TestGadget::new();
    let pool = idle_pool();
    let source = DecodeSource::Gadget(gadget.id().to_owned());
    let (entered, entered_at) = mpsc::channel();
    let (gate, at) = mpsc::channel::<()>();
    let at = Arc::new(Mutex::new(at));
    let jobs: Vec<_> = (0..2)
        .map(|_| {
            let (entered, at) = (entered.clone(), Arc::clone(&at));
            pool.spawn_for(source.clone(), move || {
                torchsnap_base::best_effort::discard(entered.send(()), "the test may be over");
                let at = at.lock().expect("not poisoned");
                torchsnap_base::best_effort::discard(
                    at.recv_timeout(GATE_TIMEOUT),
                    "an opened gate",
                );
            })
            .expect("room")
        })
        .collect();
    for _ in 0..2 {
        entered_at
            .recv_timeout(GATE_TIMEOUT)
            .expect("the job starts");
    }
    for id in pool.running_ids(&source) {
        pool.mark_job(&source, id);
    }
    assert!(matches!(
        pool.spawn_for(source.clone(), || ()),
        Err(PoolRefused)
    ));

    apply_enabled_setting(
        &gadget,
        &AtomicBool::new(false),
        &AtomicBool::new(false),
        &EnableFailures::default(),
        &StartRecords {
            pool: &pool,
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        true,
    );

    assert!(
        pool.spawn_for(source, || ()).is_ok(),
        "the start freed no place"
    );
    drop(gate);
    for job in jobs {
        torchsnap_base::runtime::block_on(job).expect("the job ends");
    }
}

#[test]
fn turning_a_gadget_on_leaves_the_hung_decodes_of_another_pool_held() {
    use torchsnap_gadget_services::images::image_pool::{DecodeSource, PoolRefused};
    let gadget = TestGadget::new();
    let pool = idle_pool();
    let source = DecodeSource::Gadget(gadget.id().to_owned());
    let (entered, entered_at) = mpsc::channel();
    let (gate, at) = mpsc::channel::<()>();
    let at = Arc::new(Mutex::new(at));
    let jobs: Vec<_> = (0..2)
        .map(|_| {
            let (entered, at) = (entered.clone(), Arc::clone(&at));
            pool.spawn_for(source.clone(), move || {
                torchsnap_base::best_effort::discard(entered.send(()), "the test may be over");
                let at = at.lock().expect("not poisoned");
                torchsnap_base::best_effort::discard(
                    at.recv_timeout(GATE_TIMEOUT),
                    "an opened gate",
                );
            })
            .expect("room")
        })
        .collect();
    for _ in 0..2 {
        entered_at
            .recv_timeout(GATE_TIMEOUT)
            .expect("the job starts");
    }
    for id in pool.running_ids(&source) {
        pool.mark_job(&source, id);
    }

    // A gadget with the same id starts against another pool, as it does in
    // any other test of this module running at the same time.
    apply_enabled_setting(
        &TestGadget::new(),
        &AtomicBool::new(false),
        &AtomicBool::new(false),
        &EnableFailures::default(),
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        true,
    );

    assert!(
        matches!(pool.spawn_for(source, || ()), Err(PoolRefused)),
        "another start freed this pool's places"
    );
    drop(gate);
    for job in jobs {
        torchsnap_base::runtime::block_on(job).expect("the job ends");
    }
}

#[test]
fn turning_a_failed_gadget_on_again_retries_enable() {
    let gadget = TestGadget::failing("no clipboard");
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(false);
    enable_gadget(&gadget, &active, &failures);
    gadget.fail_with(None);

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        false,
    );
    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        true,
    );

    assert_eq!(gadget.enables.load(Ordering::SeqCst), 2);
    assert!(active.load(Ordering::SeqCst));
    assert_eq!(failure_of(&failures), None);
}

#[test]
fn turning_a_failed_gadget_on_again_records_a_new_failure() {
    let gadget = TestGadget::failing("no clipboard");
    let active = AtomicBool::new(false);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(false);

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        true,
    );

    assert!(!active.load(Ordering::SeqCst));
    assert_eq!(
        failure_of(&failures).as_deref(),
        Some("start the gadget: no clipboard")
    );
}

#[test]
fn turning_a_running_gadget_off_calls_disable() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(true);

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        false,
    );

    assert_eq!(gadget.disables.load(Ordering::SeqCst), 1);
    assert!(!active.load(Ordering::SeqCst));
}

#[test]
fn turning_on_an_already_active_gadget_does_nothing() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(true);

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &ProblemNotes::default(),
        },
        true,
    );

    assert_eq!(gadget.enables.load(Ordering::SeqCst), 0);
    assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
}

// -----------------------------------------------------
// retry_allowed
// -----------------------------------------------------

#[test]
fn a_gadget_that_is_turned_on_may_be_retried() {
    assert!(retry_allowed(Some(&serde_json::json!(true))).is_ok());
}

#[test]
fn a_gadget_that_is_turned_off_is_not_retried() {
    let error = retry_allowed(Some(&serde_json::json!(false))).expect_err("turned off");

    assert!(error.to_string().contains("turned off"), "{error}");
}

#[test]
fn a_gadget_without_a_stored_setting_is_not_retried() {
    assert!(retry_allowed(None).is_err());
}

#[test]
fn a_stored_setting_that_is_not_a_bool_is_not_retried() {
    assert!(retry_allowed(Some(&serde_json::json!("true"))).is_err());
}

// -----------------------------------------------------
// retry_with
// -----------------------------------------------------

/// Runs `retry_with` against stored values read in turn, and
/// returns its result with the switch values it dispatched.
fn retry_reading(stored: &[Option<serde_json::Value>]) -> (anyhow::Result<()>, Vec<bool>) {
    let reads = Mutex::new(stored.iter().cloned());
    let dispatched = Mutex::new(Vec::new());
    let result = retry_with(
        || {
            reads
                .lock()
                .expect("not poisoned")
                .next()
                .expect("the test supplies every read")
        },
        |on| dispatched.lock().expect("not poisoned").push(on),
    );
    (result, dispatched.into_inner().expect("not poisoned"))
}

#[test]
fn a_retry_of_a_gadget_that_stays_on_dispatches_only_the_start() {
    let on = Some(serde_json::json!(true));

    let (result, dispatched) = retry_reading(&[on.clone(), on]);

    assert!(result.is_ok());
    assert_eq!(dispatched, [true]);
}

#[test]
fn a_retry_of_a_gadget_that_is_off_dispatches_nothing() {
    let (result, dispatched) = retry_reading(&[Some(serde_json::json!(false))]);

    assert!(result.is_err());
    assert!(dispatched.is_empty());
}

#[test]
fn a_retry_of_a_gadget_without_a_stored_setting_dispatches_nothing() {
    let (result, dispatched) = retry_reading(&[None]);

    assert!(result.is_err());
    assert!(dispatched.is_empty());
}

#[test]
fn a_retry_turns_the_gadget_off_again_when_it_was_switched_off_meanwhile() {
    let (result, dispatched) = retry_reading(&[
        Some(serde_json::json!(true)),
        Some(serde_json::json!(false)),
    ]);

    assert!(result.is_ok());
    assert_eq!(dispatched, [true, false]);
}

#[test]
fn turning_a_crashed_gadget_on_drops_the_note_of_its_crash() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(false);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(false);
    let crashes = CrashNotes::default();
    crashes.record(&gid("broken"), "unreachable".into());

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &crashes,
            problems: &ProblemNotes::default(),
        },
        true,
    );

    assert!(crashes.snapshot().is_empty());
    assert_eq!(gadget.enables.load(Ordering::SeqCst), 1);
}

#[test]
fn turning_a_crashed_gadget_off_keeps_the_note_of_its_crash() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(false);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(false);
    let crashes = CrashNotes::default();
    crashes.record(&gid("broken"), "unreachable".into());

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &crashes,
            problems: &ProblemNotes::default(),
        },
        false,
    );

    assert_eq!(crashes.snapshot().len(), 1);
    assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
}

#[test]
fn turning_a_gadget_on_or_off_drops_its_problem_note() {
    for new_enabled in [true, false] {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(!new_enabled);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(!new_enabled);
        let problems = ProblemNotes::default();
        problems.record(&gid("broken"), "token expired".into());

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &StartRecords {
                pool: &idle_pool(),
                crashes: &CrashNotes::default(),
                problems: &problems,
            },
            new_enabled,
        );

        assert!(problems.snapshot().is_empty(), "switch to {new_enabled}");
    }
}

#[test]
fn a_gadget_that_keeps_running_keeps_its_problem_note() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(true);
    let problems = ProblemNotes::default();
    problems.record(&gid("broken"), "token expired".into());

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &CrashNotes::default(),
            problems: &problems,
        },
        true,
    );

    assert_eq!(problems.snapshot().len(), 1);
}

// -----------------------------------------------------
// start_gadget
// -----------------------------------------------------

#[test]
fn a_started_gadget_runs() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let running = AtomicBool::new(false);

    let failed = start_gadget(&gadget, &active, &running, &EnableFailures::default());

    assert!(!failed);
    assert!(running.load(Ordering::SeqCst));
}

#[test]
fn a_gadget_whose_enable_failed_does_not_run() {
    let gadget = TestGadget::failing("no clipboard");
    let active = AtomicBool::new(true);
    let running = AtomicBool::new(false);

    let failed = start_gadget(&gadget, &active, &running, &EnableFailures::default());

    assert!(failed);
    assert!(!running.load(Ordering::SeqCst));
}

#[test]
fn a_crash_right_after_enable_returned_leaves_the_gadget_not_running() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let running = AtomicBool::new(false);

    // What the crash hook does: switch off and clear `running`.
    start_with(
        &gadget,
        &active,
        &running,
        &EnableFailures::default(),
        || {
            active.store(false, Ordering::SeqCst);
            running.store(false, Ordering::SeqCst);
        },
    );

    assert!(!running.load(Ordering::SeqCst));
}

#[test]
fn a_gadget_switched_off_while_it_started_does_not_run() {
    let (gadget, started, release) = TestGadget::new().gated();
    let gadget = Arc::new(gadget);
    let active = Arc::new(AtomicBool::new(true));
    let running = Arc::new(AtomicBool::new(false));

    let worker = {
        let (gadget, active, running) = (
            Arc::clone(&gadget),
            Arc::clone(&active),
            Arc::clone(&running),
        );
        std::thread::spawn(move || {
            start_gadget(&*gadget, &active, &running, &EnableFailures::default())
        })
    };
    started
        .recv_timeout(GATE_TIMEOUT)
        .expect("the gated enable did not start within 10 s");
    active.store(false, Ordering::SeqCst);
    release.send(()).expect("enable waits");
    worker.join().expect("enable finishes");

    assert!(!running.load(Ordering::SeqCst));
}

#[test]
fn a_start_clears_the_host_notes_a_restart_ends_and_turning_off_keeps_them() {
    let console = Collector::new(true).log().for_gadget("broken");
    let notes = ProblemNotes::default();
    for kind in [
        HostNoteKind::Pictures,
        HostNoteKind::SqlWorker,
        HostNoteKind::SlowCall,
    ] {
        notes.set_host_note(&gid("broken"), kind, format!("{kind:?}"), &console);
    }
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let running = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let crashes = CrashNotes::default();

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &crashes,
            problems: &notes,
        },
        false,
    );
    assert_eq!(
        notes_of(&notes, &gid("broken")).len(),
        3,
        "turning off keeps every note"
    );

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &StartRecords {
            pool: &idle_pool(),
            crashes: &crashes,
            problems: &notes,
        },
        true,
    );
    assert_eq!(
        notes_of(&notes, &gid("broken")),
        [(HostNoteKind::SqlWorker, "SqlWorker".to_owned())],
        "a worker that outlived the gadget runs on"
    );
    assert!(HostNoteKind::Pictures.clears_on_start());
    assert!(HostNoteKind::SlowCall.clears_on_start());
    assert!(!HostNoteKind::SqlWorker.clears_on_start());
}
