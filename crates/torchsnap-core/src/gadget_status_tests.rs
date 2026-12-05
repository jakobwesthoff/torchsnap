// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::time::Duration;

/// How long a test waits at a gate before it fails instead of
/// hanging the whole test binary.
const GATE_TIMEOUT: Duration = Duration::from_secs(10);

use super::*;
use crate::commands::types::NativeOutcome;
use crate::gadget_contract::ErasedSearch;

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
    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for TestGadget {
    fn id(&self) -> &str {
        "broken"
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
        BTreeMap::from([(
            "broken".to_string(),
            "start the gadget: no clipboard".to_string()
        )])
    );
}

#[test]
fn a_successful_enable_clears_an_earlier_failure() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let failures = EnableFailures::default();
    failures.record("broken", "earlier".into());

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
    failures.record("broken", "earlier".into());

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
        &CrashNotes::default(),
        &ProblemNotes::default(),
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
        &CrashNotes::default(),
        &ProblemNotes::default(),
        false,
    );

    assert_eq!(failure_of(&failures), None);
    assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
}

#[test]
fn turning_a_gadget_on_gives_it_the_picture_places_its_hung_decodes_held() {
    use crate::runtime::{DecodeSource, ImagePool, PoolRefused};
    let gadget = TestGadget::new();
    let pool = ImagePool::shared();
    let source = DecodeSource::Gadget(gadget.id().to_owned());
    let (entered, entered_at) = mpsc::channel();
    let (gate, at) = mpsc::channel::<()>();
    let at = Arc::new(Mutex::new(at));
    let jobs: Vec<_> = (0..2)
        .map(|_| {
            let (entered, at) = (entered.clone(), Arc::clone(&at));
            pool.spawn_for(source.clone(), move || {
                crate::best_effort::discard(entered.send(()), "the test may be over");
                let at = at.lock().expect("not poisoned");
                crate::best_effort::discard(at.recv_timeout(GATE_TIMEOUT), "an opened gate");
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
        &CrashNotes::default(),
        &ProblemNotes::default(),
        true,
    );

    assert!(
        pool.spawn_for(source, || ()).is_ok(),
        "the start freed no place"
    );
    drop(gate);
    for job in jobs {
        crate::runtime::block_on(job).expect("the job ends");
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
        &CrashNotes::default(),
        &ProblemNotes::default(),
        false,
    );
    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &CrashNotes::default(),
        &ProblemNotes::default(),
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
        &CrashNotes::default(),
        &ProblemNotes::default(),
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
        &CrashNotes::default(),
        &ProblemNotes::default(),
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
        &CrashNotes::default(),
        &ProblemNotes::default(),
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

// -----------------------------------------------------
// EnableFailures
// -----------------------------------------------------

#[test]
fn on_change_runs_only_when_the_failures_change() {
    let failures = EnableFailures::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    failures.set_on_change(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    failures.clear("broken");
    failures.record("broken", "no clipboard".into());
    failures.record("broken", "no clipboard".into());
    failures.record("broken", "no display".into());
    failures.clear("broken");
    failures.clear("broken");

    assert_eq!(changes.load(Ordering::SeqCst), 3);
}

#[test]
fn on_change_may_read_the_failures() {
    let failures = Arc::new(EnableFailures::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    {
        let reader = Arc::downgrade(&failures);
        let seen = Arc::clone(&seen);
        failures.set_on_change(move || {
            let failures = reader.upgrade().expect("failures outlive the callback");
            seen.lock().expect("not poisoned").push(failures.snapshot());
        });
    }

    failures.record("broken", "no clipboard".into());

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        [BTreeMap::from([(
            "broken".to_string(),
            "no clipboard".to_string()
        )])]
    );
}

// -----------------------------------------------------
// CrashNotes
// -----------------------------------------------------

#[test]
fn a_crash_note_is_announced_once_per_change() {
    let notes = CrashNotes::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    notes.set_on_change(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    notes.record("broken", "unreachable".into());
    notes.record("broken", "unreachable".into());
    notes.clear("broken");
    notes.clear("broken");

    assert_eq!(changes.load(Ordering::SeqCst), 2);
}

#[test]
fn turning_a_crashed_gadget_on_drops_the_note_of_its_crash() {
    let gadget = TestGadget::new();
    let active = AtomicBool::new(false);
    let failures = EnableFailures::default();
    let running = AtomicBool::new(false);
    let crashes = CrashNotes::default();
    crashes.record("broken", "unreachable".into());

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &crashes,
        &ProblemNotes::default(),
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
    crashes.record("broken", "unreachable".into());

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &crashes,
        &ProblemNotes::default(),
        false,
    );

    assert_eq!(crashes.snapshot().len(), 1);
    assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
}

// -----------------------------------------------------
// ProblemNotes
// -----------------------------------------------------

#[test]
fn a_problem_note_is_announced_once_per_change() {
    let notes = ProblemNotes::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    notes.set_on_change(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    notes.record("flaky", "token expired".into());
    notes.record("flaky", "token expired".into());
    notes.clear("flaky");
    notes.clear("flaky");

    assert_eq!(changes.load(Ordering::SeqCst), 2);
}

#[test]
fn a_problem_note_keeps_the_latest_text_per_gadget() {
    let notes = ProblemNotes::default();

    notes.record("flaky", "token expired".into());
    notes.record("flaky", "service down".into());
    notes.record("other", "no network".into());

    assert_eq!(
        notes.snapshot(),
        BTreeMap::from([
            ("flaky".to_string(), "service down".to_string()),
            ("other".to_string(), "no network".to_string()),
        ])
    );
}

#[test]
fn turning_a_gadget_on_or_off_drops_its_problem_note() {
    for new_enabled in [true, false] {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(!new_enabled);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(!new_enabled);
        let problems = ProblemNotes::default();
        problems.record("broken", "token expired".into());

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &problems,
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
    problems.record("broken", "token expired".into());

    apply_enabled_setting(
        &gadget,
        &active,
        &running,
        &failures,
        &CrashNotes::default(),
        &problems,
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

// -----------------------------------------------------
// host notes
// -----------------------------------------------------

use crate::console::{Collector, Level};

/// The messages and levels of the records `collector` holds.
fn records(collector: &Collector) -> Vec<(Level, String)> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.host")
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

fn notes_of(notes: &ProblemNotes, gadget: &str) -> Vec<(HostNoteKind, String)> {
    notes
        .host_notes()
        .remove(gadget)
        .unwrap_or_default()
        .into_iter()
        .map(|note| (note.kind, note.text))
        .collect()
}

#[test]
fn a_host_note_is_kept_by_its_kind_and_written_once_per_text() {
    let collector = Collector::new(true);
    let console = collector.log().for_gadget("things");
    let notes = ProblemNotes::default();

    notes.set_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );
    notes.set_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );
    notes.set_host_note(
        "things",
        HostNoteKind::Pictures,
        "Its pictures are paused".into(),
        &console,
    );
    assert_eq!(
        notes_of(&notes, "things"),
        [
            (HostNoteKind::Pictures, "Its pictures are paused".to_owned()),
            (HostNoteKind::SlowCall, "Its calls are slow".to_owned()),
        ],
        "in the order of their kind"
    );
    notes.set_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are slower".into(),
        &console,
    );
    assert_eq!(
        records(&collector),
        [
            (Level::Warn, "Its calls are slow".to_owned()),
            (Level::Warn, "Its pictures are paused".to_owned()),
            (Level::Warn, "Its calls are slower".to_owned()),
        ],
        "an unchanged text writes no second record"
    );
}

#[test]
fn clearing_a_host_note_writes_its_resolution_only_when_one_was_there() {
    let collector = Collector::new(true);
    let console = collector.log().for_gadget("things");
    let notes = ProblemNotes::default();
    notes.clear_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are fast again",
        &console,
    );
    assert!(records(&collector).is_empty());

    notes.set_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );
    notes.clear_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are fast again",
        &console,
    );
    assert!(notes.host_notes().is_empty());
    assert_eq!(
        records(&collector).last(),
        Some(&(Level::Info, "Its calls are fast again".to_owned()))
    );
}

#[test]
fn host_notes_and_the_gadgets_own_problem_never_clear_each_other() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = ProblemNotes::default();
    notes.record("things", "token expired".into());
    notes.set_host_note(
        "things",
        HostNoteKind::SlowCall,
        "Its calls are slow".into(),
        &console,
    );

    notes.clear("things");
    assert_eq!(
        notes_of(&notes, "things").len(),
        1,
        "clear-problem keeps it"
    );

    notes.record("things", "token expired".into());
    notes.clear_host_note("things", HostNoteKind::SlowCall, "fast", &console);
    assert_eq!(
        notes.snapshot().get("things").map(String::as_str),
        Some("token expired")
    );
}

#[test]
fn a_host_note_is_cleaned_and_cut_like_a_problem() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = ProblemNotes::default();
    notes.set_host_note(
        "things",
        HostNoteKind::SlowCall,
        format!("a\u{202e}b{}", "x".repeat(600)),
        &console,
    );
    let [(_, text)] = &notes_of(&notes, "things")[..] else {
        panic!("one note");
    };
    assert!(text.starts_with("ab"));
    assert_eq!(text.chars().count(), 500);
}

#[test]
fn a_change_of_a_host_note_is_announced() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = ProblemNotes::default();
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&changes);
    notes.set_on_change(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    notes.set_host_note("things", HostNoteKind::SlowCall, "slow".into(), &console);
    notes.set_host_note("things", HostNoteKind::SlowCall, "slow".into(), &console);
    notes.clear_host_note("things", HostNoteKind::SlowCall, "fast", &console);
    assert_eq!(changes.load(Ordering::SeqCst), 2);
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
        notes.set_host_note("broken", kind, format!("{kind:?}"), &console);
    }
    let gadget = TestGadget::new();
    let active = AtomicBool::new(true);
    let running = AtomicBool::new(true);
    let failures = EnableFailures::default();
    let crashes = CrashNotes::default();

    apply_enabled_setting(
        &gadget, &active, &running, &failures, &crashes, &notes, false,
    );
    assert_eq!(
        notes_of(&notes, "broken").len(),
        3,
        "turning off keeps every note"
    );

    apply_enabled_setting(
        &gadget, &active, &running, &failures, &crashes, &notes, true,
    );
    assert_eq!(
        notes_of(&notes, "broken"),
        [(HostNoteKind::SqlWorker, "SqlWorker".to_owned())],
        "a worker that outlived the gadget runs on"
    );
    assert!(HostNoteKind::Pictures.clears_on_start());
    assert!(HostNoteKind::SlowCall.clears_on_start());
    assert!(!HostNoteKind::SqlWorker.clears_on_start());
}

#[test]
fn a_gadgets_host_notes_handle_sets_and_clears_the_notes_of_its_gadget() {
    let collector = Collector::new(true);
    let notes = Arc::new(ProblemNotes::default());
    let handle = HostNotes::new(
        "things",
        Arc::clone(&notes),
        collector.log().for_gadget("things"),
    );
    let copy = handle.clone();

    copy.set(HostNoteKind::SlowCall, "Its calls are slow");
    assert_eq!(
        notes_of(&notes, "things"),
        [(HostNoteKind::SlowCall, "Its calls are slow".to_owned())]
    );
    handle.clear(HostNoteKind::SlowCall, "Its calls are fast again");
    assert!(notes.host_notes().is_empty());
    let gadgets: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.host")
        .map(|record| record.gadget.clone())
        .collect();
    assert_eq!(
        gadgets,
        [Some("things".to_owned()), Some("things".to_owned())]
    );
}

#[test]
fn the_debug_form_of_a_host_notes_handle_names_the_gadget_and_nothing_else() {
    let handle = HostNotes::new(
        "things",
        Arc::new(ProblemNotes::default()),
        Collector::new(true).log().for_gadget("things"),
    );
    assert_eq!(
        format!("{handle:?}"),
        "HostNotes { gadget_id: \"things\", .. }"
    );
}

#[test]
fn a_start_that_clears_the_last_note_of_a_gadget_drops_the_gadget_from_the_list() {
    let console = Collector::new(true).log().for_gadget("things");
    let notes = ProblemNotes::default();
    notes.set_host_note("things", HostNoteKind::Pictures, "held".into(), &console);
    notes.set_host_note("others", HostNoteKind::SlowCall, "slow".into(), &console);

    notes.clear_host_notes_on_start("things");

    let listed: Vec<String> = notes.host_notes().into_keys().collect();
    assert_eq!(listed, ["others"], "no empty entry stays behind");
}
