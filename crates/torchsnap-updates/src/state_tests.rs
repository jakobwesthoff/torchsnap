// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::VecDeque;
use std::sync::mpsc;

use serde_json::json;

use super::super::backend::{CheckError, InstallError};
use super::super::download::DownloadError;
use super::super::feed::Target;
use super::super::{failure_detail, failure_sentence};
use super::*;
use torchsnap_base::settings::store::{Durability, FileSettingsStore};

const DOWNLOAD_URL: &str = "https://example.invalid/Torchsnap.dmg";

fn available(version: &str, location_problem: Option<LocationProblem>) -> Phase {
    Phase::Available(Available {
        installed: "0.11.1".into(),
        version: version.into(),
        releases: vec![],
        pending_gadget_changes: 0,
        location_problem,
        download_url: DOWNLOAD_URL.into(),
    })
}

fn downloading() -> Phase {
    Phase::Downloading {
        version: "0.12.0".into(),
        downloaded: 0,
        total: None,
    }
}

fn installing() -> Phase {
    Phase::Installing {
        version: "0.12.0".into(),
    }
}

fn failed(step: FailedStep, message: &str) -> Phase {
    Phase::Failed {
        step,
        error: SharedError::from(anyhow::anyhow!("{message}")),
        download_url: step.retries_install().then(|| DOWNLOAD_URL.into()),
    }
}

fn v(text: &str) -> Version {
    Version::parse(text).expect("test versions are valid")
}

fn offer(version: &str, feed: Value, location_problem: Option<LocationProblem>) -> Offer {
    Offer::new(
        v(version),
        Some("notes".into()),
        None,
        feed,
        location_problem,
        DOWNLOAD_URL.into(),
        Target {
            url: "https://example.invalid/Torchsnap.app.tar.gz"
                .parse()
                .expect("the test URL is valid"),
            signature: String::new(),
        },
    )
}

// ---- decisions ----

#[test]
fn automatic_checks_need_an_explicit_true() {
    assert!(!automatic_checks_enabled(None));
    assert!(!automatic_checks_enabled(Some(&json!(false))));
    assert!(!automatic_checks_enabled(Some(&json!("true"))));
    assert!(automatic_checks_enabled(Some(&json!(true))));
}

#[test]
fn setting_keys_match_those_of_releases_up_to_0_16() {
    assert_eq!(UpdatesAutomaticChecks::KEY, "updates.automatic_checks");
    assert_eq!(UpdatesLastCheck::KEY, "updates.last_check");
    assert_eq!(UpdatesSkippedVersion::KEY, "updates.skipped_version");
}

#[test]
fn automatic_checks_keep_quiet_about_a_skipped_version() {
    assert!(!offers(Trigger::Automatic, "0.12.0", Some("0.12.0")));
    assert!(offers(Trigger::Automatic, "0.12.1", Some("0.12.0")));
    assert!(offers(Trigger::Automatic, "0.12.0", None));
}

#[test]
fn manual_checks_offer_a_skipped_version() {
    assert!(offers(Trigger::Manual, "0.12.0", Some("0.12.0")));
}

#[test]
fn only_downloading_and_installing_hold_the_phase_for_an_install() {
    let holds = super::installing;
    assert!(holds(&downloading()));
    assert!(holds(&installing()));
    assert!(!holds(&Phase::Idle));
    assert!(!holds(&Phase::Checking));
    assert!(!holds(&available("0.12.0", None)));
    assert!(!holds(&failed(FailedStep::Check, "x")));
}

#[test]
fn only_an_offered_update_in_an_updatable_place_installs() {
    assert!(installable(&available("0.12.0", None)));
    assert!(!installable(&available(
        "0.12.0",
        Some(LocationProblem::DiskImage)
    )));
    assert!(!installable(&Phase::Idle));
    assert!(!installable(&downloading()));
}

#[test]
fn skip_applies_to_the_offered_version_only() {
    assert_eq!(
        skip_target(&available("0.12.0", None)).as_deref(),
        Some("0.12.0")
    );
    assert_eq!(skip_target(&Phase::Idle), None);
    assert_eq!(skip_target(&Phase::Checking), None);
}

#[test]
fn closing_settles_finished_phases_only() {
    assert!(!settles_on_close(&Phase::Checking));
    assert!(settles_on_close(&Phase::UpToDate {
        installed: "0.12.0".into()
    }));
    assert!(settles_on_close(&failed(FailedStep::Check, "x")));
    assert!(settles_on_close(&Phase::Unsupported {
        version: "0.12.0".into(),
        needs_macos: "15.0".into()
    }));
    assert!(!settles_on_close(&available("0.12.0", None)));
    assert!(!settles_on_close(&downloading()));
    assert!(!settles_on_close(&installing()));
}

#[test]
fn progress_is_reported_about_every_percent() {
    assert_eq!(progress_step(Some(28_000_000)), 280_000);
    assert_eq!(progress_step(Some(50)), 1);
    assert_eq!(progress_step(None), 256 * 1024);
}

#[test]
fn macos_versions_drop_a_zero_patch_level() {
    assert_eq!(format_macos((14, 0, 0)), "14.0");
    assert_eq!(format_macos((14, 2, 1)), "14.2.1");
}

// ---- transitions ----

const NOW_UNIX_SECONDS: i64 = 1_790_000_000;

fn found(version: &str) -> CheckEnd {
    let Phase::Available(available) = available(version, None) else {
        unreachable!("available() builds Phase::Available")
    };
    CheckEnd::Found {
        offer: Box::new(offer(version, Value::Null, None)),
        available: Box::new(available),
    }
}

#[test]
fn manual_check_shows_the_window_while_checking() {
    let mut inner = Inner::new();
    assert_eq!(
        inner.begin_check(Trigger::Manual),
        Begin::Started(Effects {
            phase: Some(Phase::Checking),
            record_last_check: false,
            show_window: true
        })
    );
    assert_eq!(inner.check, Some(Trigger::Manual));
}

#[test]
fn automatic_check_starts_silently() {
    let mut inner = Inner::new();
    assert_eq!(
        inner.begin_check(Trigger::Automatic),
        Begin::Started(Effects::default())
    );
    assert_eq!(inner.check, Some(Trigger::Automatic));
}

fn window_only() -> Begin {
    Begin::Declined(Effects {
        show_window: true,
        ..Effects::default()
    })
}

fn nothing() -> Begin {
    Begin::Declined(Effects::default())
}

/// What a request does in each situation, whoever sends it: the
/// rows are the running check (none, automatic, manual) and the
/// phase, the columns the request.
#[test]
fn a_request_for_a_check_by_situation() {
    struct Case {
        running: Option<Trigger>,
        phase: Phase,
        automatic: Begin,
        manual: Begin,
    }
    let takes_over = Begin::Declined(Effects {
        phase: Some(Phase::Checking),
        show_window: true,
        ..Effects::default()
    });
    let cases = [
        Case {
            running: Some(Trigger::Automatic),
            phase: Phase::Idle,
            automatic: nothing(),
            manual: takes_over,
        },
        Case {
            running: Some(Trigger::Manual),
            phase: Phase::Checking,
            automatic: nothing(),
            manual: window_only(),
        },
        Case {
            running: None,
            phase: available("0.12.0", None),
            automatic: Begin::Started(Effects::default()),
            manual: window_only(),
        },
        Case {
            running: Some(Trigger::Automatic),
            phase: available("0.12.0", None),
            automatic: nothing(),
            manual: window_only(),
        },
        Case {
            running: None,
            phase: downloading(),
            automatic: nothing(),
            manual: window_only(),
        },
        Case {
            running: Some(Trigger::Automatic),
            phase: installing(),
            automatic: nothing(),
            manual: window_only(),
        },
    ];
    for (index, case) in cases.into_iter().enumerate() {
        for (trigger, expected) in [
            (Trigger::Automatic, case.automatic),
            (Trigger::Manual, case.manual),
        ] {
            let mut inner = Inner::new();
            inner.check = case.running;
            inner.phase = case.phase.clone();
            let answered = inner.begin_check(trigger);
            assert_eq!(answered, expected, "case {index}, {trigger:?}");
            if let Begin::Declined(Effects {
                phase: Some(phase), ..
            }) = &answered
            {
                assert_eq!(*phase, Phase::Checking);
                assert_eq!(
                    inner.check,
                    Some(Trigger::Manual),
                    "case {index}: a run that shows Checking reports to the window"
                );
            }
        }
    }
}

#[test]
fn found_update_is_offered_and_kept() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Automatic);
    inner.last_failure_unix_seconds = Some(NOW_UNIX_SECONDS - 10);
    let effects = inner.finish_check(found("0.12.0"), None, NOW_UNIX_SECONDS);
    assert_eq!(effects.phase, Some(available("0.12.0", None)));
    assert!(effects.record_last_check);
    assert!(effects.show_window);
    assert_eq!(inner.update.map(|o| o.version), Some(v("0.12.0")));
    assert_eq!(inner.last_failure_unix_seconds, None);
    assert_eq!(inner.check, None);
}

#[test]
fn automatic_check_keeps_a_skipped_update_to_itself() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Automatic);
    let effects = inner.finish_check(found("0.12.0"), Some("0.12.0"), NOW_UNIX_SECONDS);
    assert_eq!(
        effects,
        Effects {
            phase: None,
            record_last_check: true,
            show_window: false
        }
    );
    assert!(inner.update.is_none());
}

#[test]
fn manual_check_offers_a_skipped_update() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Manual);
    let effects = inner.finish_check(found("0.12.0"), Some("0.12.0"), NOW_UNIX_SECONDS);
    assert_eq!(effects.phase, Some(available("0.12.0", None)));
    assert!(inner.update.is_some());
}

#[test]
fn manual_check_reports_up_to_date() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Manual);
    let effects = inner.finish_check(
        CheckEnd::NothingNew {
            installed: "0.12.0".into(),
        },
        None,
        NOW_UNIX_SECONDS,
    );
    assert_eq!(
        effects,
        Effects {
            phase: Some(Phase::UpToDate {
                installed: "0.12.0".into()
            }),
            record_last_check: true,
            show_window: false
        }
    );
}

#[test]
fn automatic_check_without_news_changes_nothing_visible() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Automatic);
    let effects = inner.finish_check(
        CheckEnd::NothingNew {
            installed: "0.12.0".into(),
        },
        None,
        NOW_UNIX_SECONDS,
    );
    assert_eq!(effects.phase, None);
    assert!(effects.record_last_check);
}

#[test]
fn manual_check_reports_a_release_this_mac_is_too_old_for() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Manual);
    let effects = inner.finish_check(
        CheckEnd::Unsupported {
            version: "0.13.0".into(),
            needs_macos: "15.0".into(),
        },
        None,
        NOW_UNIX_SECONDS,
    );
    assert_eq!(
        effects,
        Effects {
            phase: Some(Phase::Unsupported {
                version: "0.13.0".into(),
                needs_macos: "15.0".into()
            }),
            record_last_check: true,
            show_window: false
        }
    );
    assert!(inner.update.is_none());
}

#[test]
fn automatic_check_stays_quiet_about_an_unsupported_release() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Automatic);
    let effects = inner.finish_check(
        CheckEnd::Unsupported {
            version: "0.13.0".into(),
            needs_macos: "15.0".into(),
        },
        None,
        NOW_UNIX_SECONDS,
    );
    assert_eq!(effects.phase, None);
    assert!(effects.record_last_check);
    assert!(!effects.show_window);
}

#[test]
fn manual_failure_is_shown_and_remembered() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Manual);
    let error = SharedError::from(anyhow::anyhow!("offline: dns"));
    let effects = inner.finish_check(CheckEnd::Failed(error.clone()), None, NOW_UNIX_SECONDS);
    assert_eq!(
        effects,
        Effects {
            phase: Some(Phase::Failed {
                step: FailedStep::Check,
                error,
                download_url: None,
            }),
            record_last_check: false,
            show_window: false
        }
    );
    assert_eq!(inner.last_failure_unix_seconds, Some(NOW_UNIX_SECONDS));
    assert_eq!(inner.check, None);
}

#[test]
fn automatic_failure_is_only_remembered() {
    let mut inner = Inner::new();
    inner.begin_check(Trigger::Automatic);
    let effects = inner.finish_check(
        CheckEnd::Failed(SharedError::from(anyhow::anyhow!("offline: dns"))),
        None,
        NOW_UNIX_SECONDS,
    );
    assert_eq!(effects, Effects::default());
    assert_eq!(inner.last_failure_unix_seconds, Some(NOW_UNIX_SECONDS));
}

#[test]
fn a_claim_needs_an_installable_phase() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.12.0", Value::Null, None));
    assert!(inner.claim_install(Some("0.12.0")).is_none());
    inner.phase = available("0.12.0", None);
    assert!(inner.claim_install(Some("0.12.0")).is_some());
    inner.phase = available("0.12.0", Some(LocationProblem::DiskImage));
    assert!(inner.claim_install(Some("0.12.0")).is_none());
}

#[test]
fn a_claim_moves_to_downloading_so_the_next_one_finds_nothing() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.12.0", Value::Null, None));
    inner.phase = available("0.12.0", None);

    let (claimed, effects) = inner
        .claim_install(Some("0.12.0"))
        .expect("the offer waits");
    assert_eq!(claimed.version, v("0.12.0"));
    assert_eq!(effects.phase, Some(downloading()));
    inner.apply(&effects);

    assert!(inner.claim_install(Some("0.12.0")).is_none());
}

#[test]
fn a_claim_and_a_skip_name_the_version_on_offer() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.13.0", Value::Null, None));
    inner.phase = available("0.13.0", None);

    assert!(inner.claim_install(Some("0.12.0")).is_none());
    assert_eq!(inner.skip("0.12.0"), None);
    assert!(
        inner.claim_install(None).is_some(),
        "a retry without a version takes the offer as it is"
    );
    assert!(inner.update.is_some(), "the offer on show is untouched");
    assert_eq!(inner.skipped, None);

    assert_eq!(inner.skip("0.13.0").as_deref(), Some("0.13.0"));
    assert_eq!(inner.skipped.as_deref(), Some("0.13.0"));
}

#[test]
fn a_skipped_version_is_not_offered_to_a_check_that_read_the_settings_earlier() {
    let mut inner = Inner::new();
    inner.phase = available("0.12.0", None);
    inner.update = Some(offer("0.12.0", Value::Null, None));
    inner.skip("0.12.0");
    inner.begin_check(Trigger::Automatic);

    let effects = inner.finish_check(found("0.12.0"), None, NOW_UNIX_SECONDS);

    assert_eq!(effects.phase, None);
    assert!(!effects.show_window);
}

#[test]
fn a_stale_skip_outside_an_offer_changes_nothing() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.12.0", Value::Null, None));
    inner.phase = downloading();
    assert_eq!(inner.skip("0.12.0"), None);
    assert!(inner.update.is_some(), "the install keeps its offer");
}

#[test]
fn skip_forgets_the_update_and_names_its_version() {
    let mut inner = Inner::new();
    inner.phase = available("0.12.0", None);
    inner.update = Some(offer("0.12.0", Value::Null, None));
    assert_eq!(inner.skip("0.12.0").as_deref(), Some("0.12.0"));
    assert!(inner.update.is_none());
}

#[test]
fn a_failed_install_step_keeps_the_offer_for_a_retry() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.12.0", Value::Null, None));
    inner.phase = failed(FailedStep::Download, "x");
    assert!(inner.claim_install(Some("0.12.0")).is_some());
}

#[test]
fn a_failed_install_step_with_a_dropped_offer_has_nothing_to_retry() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.12.0", Value::Null, None));
    inner.install_failed(FailedStep::Relaunch);
    inner.phase = failed(FailedStep::Relaunch, "x");
    assert!(inner.update.is_none());
    assert!(inner.claim_install(Some("0.12.0")).is_none());
}

#[test]
fn a_failed_check_never_installs_a_stale_offer() {
    let mut inner = Inner::new();
    inner.update = Some(offer("0.12.0", Value::Null, None));
    inner.phase = failed(FailedStep::Check, "x");
    assert!(inner.claim_install(Some("0.12.0")).is_none());
}

// ---- what the window shows ----

#[test]
fn available_lists_the_releases_in_between() {
    let feed = json!({ "releases": [
        { "version": "0.12.1", "date": "2026-10-10", "notes": "b" },
        { "version": "0.12.0", "date": "2026-10-02", "notes": "a" },
        { "version": "0.11.1", "date": "2026-09-24", "notes": "old" },
    ]});
    let available = available_from_offer(&v("0.11.1"), &offer("0.12.1", feed, None), 3);
    let versions: Vec<_> = available
        .releases
        .iter()
        .map(|r| r.version.as_str())
        .collect();
    assert_eq!(versions, ["0.12.1", "0.12.0"]);
    assert_eq!(available.installed, "0.11.1");
    assert_eq!(available.pending_gadget_changes, 3);
    assert_eq!(available.download_url, DOWNLOAD_URL);
}

#[test]
fn a_feed_without_releases_falls_back_to_the_offered_notes() {
    let available = available_from_offer(
        &v("0.11.1"),
        &offer("0.12.0", json!({}), Some(LocationProblem::Translocated)),
        0,
    );
    assert_eq!(
        available.releases,
        [ReleaseNotes {
            version: "0.12.0".into(),
            date: None,
            notes: "notes".into()
        }]
    );
    assert_eq!(
        available.location_problem,
        Some(LocationProblem::Translocated)
    );
}

// ---- the machine on a fake backend ----

/// A backend that answers from queues and records what it was asked.
#[derive(Default)]
struct FakeBackend {
    checks: Mutex<VecDeque<Result<CheckOutcome, CheckError>>>,
    installs: Mutex<VecDeque<Result<(), InstallError>>>,
    relaunches: Mutex<VecDeque<Result<(), InstallError>>>,
    /// Progress the next install reports before it returns.
    progress: Mutex<Vec<Progress>>,
    check_contexts: Mutex<Vec<CheckContext>>,
    installed_versions: Mutex<Vec<Version>>,
    relaunch_calls: Mutex<u32>,
    /// Held by the next checks in turn: the check reports that it
    /// entered the backend and waits until the test releases it.
    check_gates: Mutex<VecDeque<Gate>>,
    /// The same for installs, after they reported their progress.
    install_gates: Mutex<VecDeque<Gate>>,
    /// The next check panics instead of answering.
    panic_in_check: Mutex<bool>,
    /// The next install panics instead of answering.
    panic_in_install: Mutex<bool>,
}

/// The backend's side of a gate.
struct Gate {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

/// The test's side of a gate: a thread can be held inside the backend
/// while the test drives the machine from another one, without sleeps.
struct GateHandle {
    entered: mpsc::Receiver<()>,
    release: mpsc::Sender<()>,
}

impl GateHandle {
    /// Waits until the backend call is inside its gate. A call that
    /// never gets there fails the test instead of hanging it.
    fn wait_entered(&self) {
        self.entered
            .recv_timeout(Duration::from_secs(30))
            .expect("the backend call was reached");
    }

    fn release(&self) {
        self.release
            .send(())
            .expect("the backend call still waits for its release");
    }
}

fn gate() -> (Gate, GateHandle) {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    (
        Gate {
            entered: entered_tx,
            release: release_rx,
        },
        GateHandle {
            entered: entered_rx,
            release: release_tx,
        },
    )
}

impl Gate {
    fn pass(self) {
        self.entered.send(()).expect("the test waits for the entry");
        self.release.recv().expect("the test releases the gate");
    }
}

impl UpdateBackend for FakeBackend {
    fn check(&self, context: &CheckContext) -> Result<CheckOutcome, CheckError> {
        self.check_contexts.lock().unwrap().push(context.clone());
        if std::mem::take(&mut *self.panic_in_check.lock().unwrap()) {
            panic!("scripted panic of the check");
        }
        let gate = self.check_gates.lock().unwrap().pop_front();
        if let Some(gate) = gate {
            gate.pass();
        }
        self.checks
            .lock()
            .unwrap()
            .pop_front()
            .expect("a check was scripted")
    }

    fn install(&self, offer: &Offer, progress: &dyn Fn(Progress)) -> Result<(), InstallError> {
        self.installed_versions
            .lock()
            .unwrap()
            .push(offer.version.clone());
        for step in self.progress.lock().unwrap().drain(..) {
            progress(step);
        }
        if std::mem::take(&mut *self.panic_in_install.lock().unwrap()) {
            panic!("scripted panic of the install");
        }
        let gate = self.install_gates.lock().unwrap().pop_front();
        if let Some(gate) = gate {
            gate.pass();
        }
        self.installs
            .lock()
            .unwrap()
            .pop_front()
            .expect("an install was scripted")
    }

    fn relaunch(&self) -> Result<(), InstallError> {
        *self.relaunch_calls.lock().unwrap() += 1;
        self.relaunches
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(()))
    }
}

struct Rig {
    machine: Arc<UpdateMachine>,
    backend: Arc<FakeBackend>,
    settings: Arc<FileSettingsStore>,
    events: Arc<Mutex<Vec<UpdateEvent>>>,
    clock: Arc<Mutex<i64>>,
    dir: tempfile::TempDir,
}

fn rig() -> Rig {
    rig_over(|settings| settings)
}

/// A rig whose machine reads its settings through `wrap`.
fn rig_over(wrap: impl FnOnce(Arc<FileSettingsStore>) -> Arc<dyn SettingsStore>) -> Rig {
    rig_with(wrap, |_| {})
}

/// A rig whose event callback also runs `observe`, after it noted the
/// event.
fn rig_with(
    wrap: impl FnOnce(Arc<FileSettingsStore>) -> Arc<dyn SettingsStore>,
    observe: impl Fn(&UpdateEvent) + Send + Sync + 'static,
) -> Rig {
    let dir = tempfile::tempdir().expect("temp dir");
    let backend = Arc::new(FakeBackend::default());
    let settings = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let clock = Arc::new(Mutex::new(NOW_UNIX_SECONDS));
    let mut config = UpdateConfig::new(
        backend.clone(),
        wrap(settings.clone()),
        dir.path().join("data"),
        CheckContext {
            installed: v("0.11.1"),
            os_version: (15, 1, 0),
        },
    );
    let sink = events.clone();
    config.events = Box::new(move |event| {
        sink.lock().unwrap().push(event.clone());
        observe(&event);
    });
    let time = clock.clone();
    config.now_unix_seconds = Box::new(move || *time.lock().unwrap());
    config.pending_gadget_changes = Box::new(|| 2);
    Rig {
        machine: Arc::new(UpdateMachine::new(config)),
        backend,
        settings,
        events,
        clock,
        dir,
    }
}

/// A rig whose event callback also runs `observe` with the machine,
/// the way a listener that reads or calls the machine would.
fn rig_observed(observe: impl Fn(&UpdateEvent, &UpdateMachine) + Send + Sync + 'static) -> Rig {
    let slot: Arc<std::sync::OnceLock<std::sync::Weak<UpdateMachine>>> = Arc::default();
    let seen = slot.clone();
    let rig = rig_with(
        |settings| settings,
        move |event| {
            if let Some(machine) = seen.get().and_then(std::sync::Weak::upgrade) {
                observe(event, &machine);
            }
        },
    );
    slot.set(Arc::downgrade(&rig.machine))
        .expect("the slot is set once");
    rig
}

/// The text of a panic payload.
fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    match payload.downcast::<String>() {
        Ok(text) => *text,
        Err(payload) => payload
            .downcast_ref::<&str>()
            .map_or_else(|| "(not text)".to_owned(), |text| (*text).to_owned()),
    }
}

impl Rig {
    fn script_check(&self, outcome: Result<CheckOutcome, CheckError>) {
        self.backend.checks.lock().unwrap().push_back(outcome);
    }

    fn script_install(&self, result: Result<(), InstallError>) {
        self.backend.installs.lock().unwrap().push_back(result);
    }

    fn gate_next_check(&self) -> GateHandle {
        let (backend_side, test_side) = gate();
        self.backend
            .check_gates
            .lock()
            .unwrap()
            .push_back(backend_side);
        test_side
    }

    fn gate_next_install(&self) -> GateHandle {
        let (backend_side, test_side) = gate();
        self.backend
            .install_gates
            .lock()
            .unwrap()
            .push_back(backend_side);
        test_side
    }

    fn events(&self) -> Vec<UpdateEvent> {
        self.events.lock().unwrap().clone()
    }

    fn phases(&self) -> Vec<Phase> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                UpdateEvent::PhaseChanged(phase) => Some(phase),
                UpdateEvent::ShowWindow => None,
            })
            .collect()
    }

    fn data_dir(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn checks_made(&self) -> usize {
        self.backend.check_contexts.lock().unwrap().len()
    }

    fn offered(&self, version: &str) {
        self.script_check(Ok(CheckOutcome::Available(Box::new(offer(
            version,
            json!({ "releases": [{ "version": version, "notes": "n" }] }),
            None,
        )))));
    }
}

fn unreachable_feed() -> CheckError {
    CheckError::Unreachable(DownloadError::Transport("dns".into()))
}

#[test]
fn a_manual_check_passes_the_running_version_and_os_to_the_backend() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(
        *rig.backend.check_contexts.lock().unwrap(),
        [CheckContext {
            installed: v("0.11.1"),
            os_version: (15, 1, 0)
        }]
    );
}

#[test]
fn a_manual_check_without_news_walks_checking_then_up_to_date() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(
        rig.events(),
        [
            UpdateEvent::PhaseChanged(Phase::Checking),
            UpdateEvent::ShowWindow,
            UpdateEvent::PhaseChanged(Phase::UpToDate {
                installed: "0.11.1".into()
            }),
        ]
    );
    assert_eq!(
        rig.settings.get(UpdatesLastCheck::KEY),
        Some(json!(NOW_UNIX_SECONDS))
    );
}

#[test]
fn a_found_update_is_offered_with_its_notes_and_the_gadget_hint() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    let Phase::Available(available) = rig.machine.phase() else {
        panic!("expected an offer, got {:?}", rig.machine.phase());
    };
    assert_eq!(available.version, "0.12.0");
    assert_eq!(available.installed, "0.11.1");
    assert_eq!(available.pending_gadget_changes, 2);
    assert_eq!(available.releases.len(), 1);
    assert!(rig.events().contains(&UpdateEvent::ShowWindow));
    assert_eq!(
        rig.settings.get(UpdatesLastCheck::KEY),
        Some(json!(NOW_UNIX_SECONDS))
    );
}

#[test]
fn an_automatic_check_skips_the_skipped_version_but_a_manual_one_does_not() {
    let rig = rig();
    rig.settings
        .set(UpdatesSkippedVersion::KEY, json!("0.12.0"));
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    assert_eq!(rig.machine.phase(), Phase::Idle);
    assert!(rig.events().is_empty());

    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    assert!(matches!(rig.machine.phase(), Phase::Available(_)));
}

#[test]
fn a_manual_check_shows_the_failure_worded_for_the_window() {
    let rig = rig();
    rig.script_check(Err(unreachable_feed()));
    rig.machine.run_check(Trigger::Manual);
    let Phase::Failed {
        step,
        error,
        download_url,
    } = rig.machine.phase()
    else {
        panic!("expected a failure");
    };
    assert_eq!(download_url, None, "a failed check offers no download");
    assert_eq!(step, FailedStep::Check);
    assert_eq!(failure_sentence(&error), unreachable_feed().sentence());
    assert!(failure_detail(&error).contains("dns"));
    assert!(
        matches!(
            error.downcast_ref::<CheckError>(),
            Some(CheckError::Unreachable(_))
        ),
        "the phase keeps the typed error: {error:?}"
    );
    assert_eq!(rig.settings.get(UpdatesLastCheck::KEY), None);
}

#[test]
fn an_automatic_failure_is_silent() {
    let rig = rig();
    rig.script_check(Err(unreachable_feed()));
    rig.machine.run_check(Trigger::Automatic);
    assert!(rig.events().is_empty());
    assert_eq!(rig.machine.phase(), Phase::Idle);
}

#[test]
fn an_unsupported_release_is_reported_manually_and_never_installable() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::Unsupported {
        version: v("0.13.0"),
        needs: (26, 0, 0),
    }));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(
        rig.machine.phase(),
        Phase::Unsupported {
            version: "0.13.0".into(),
            needs_macos: "26.0".into()
        }
    );
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall
    );
    assert_eq!(
        rig.settings.get(UpdatesLastCheck::KEY),
        Some(json!(NOW_UNIX_SECONDS))
    );
}

#[test]
fn a_manual_check_during_a_running_one_only_shows_the_window() {
    let rig = rig();
    rig.machine.lock().check = Some(Trigger::Manual);
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(rig.events(), [UpdateEvent::ShowWindow]);
    assert_eq!(rig.checks_made(), 0);
}

#[test]
fn an_automatic_check_during_a_running_one_does_nothing() {
    let rig = rig();
    rig.machine.lock().check = Some(Trigger::Automatic);
    rig.machine.run_check(Trigger::Automatic);
    assert!(rig.events().is_empty());
}

// ---- requests that overlap another one ----

fn up_to_date() -> Phase {
    Phase::UpToDate {
        installed: "0.11.1".into(),
    }
}

/// A check the scheduler started and a backend that holds it, then
/// the machine's state after `during` ran on the main thread and the
/// held check was released.
fn with_held_automatic_check(
    rig: &Rig,
    during: impl FnOnce(&Rig) -> (Phase, Vec<UpdateEvent>),
) -> (Phase, Vec<UpdateEvent>) {
    let gate = rig.gate_next_check();
    std::thread::scope(|scope| {
        scope.spawn(|| rig.machine.run_check(Trigger::Automatic));
        gate.wait_entered();
        let seen = during(rig);
        gate.release();
        seen
    })
}

#[test]
fn a_manual_check_joining_an_automatic_one_shows_its_result() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));

    let (while_running, events) = with_held_automatic_check(&rig, |rig| {
        rig.machine.run_check(Trigger::Manual);
        (rig.machine.phase(), rig.events())
    });

    assert_eq!(while_running, Phase::Checking);
    assert_eq!(
        events,
        [
            UpdateEvent::PhaseChanged(Phase::Checking),
            UpdateEvent::ShowWindow
        ]
    );
    assert_eq!(rig.machine.phase(), up_to_date());
    assert_eq!(rig.checks_made(), 1, "the manual request joined the run");
}

#[test]
fn a_manual_check_joining_an_automatic_one_shows_its_failure() {
    let rig = rig();
    rig.script_check(Err(unreachable_feed()));

    with_held_automatic_check(&rig, |rig| {
        rig.machine.run_check(Trigger::Manual);
        (rig.machine.phase(), rig.events())
    });

    assert!(
        matches!(
            rig.machine.phase(),
            Phase::Failed {
                step: FailedStep::Check,
                ..
            }
        ),
        "{:?}",
        rig.machine.phase()
    );
}

#[test]
fn a_manual_check_joining_a_manual_one_only_shows_the_window() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));
    let gate = rig.gate_next_check();

    let events = std::thread::scope(|scope| {
        scope.spawn(|| rig.machine.run_check(Trigger::Manual));
        gate.wait_entered();
        let before = rig.events().len();
        rig.machine.run_check(Trigger::Manual);
        let events = rig.events().split_off(before);
        gate.release();
        events
    });

    assert_eq!(events, [UpdateEvent::ShowWindow]);
    assert_eq!(rig.checks_made(), 1);
}

#[test]
fn closing_the_window_during_a_check_keeps_checking() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));
    let gate = rig.gate_next_check();

    let after_close = std::thread::scope(|scope| {
        scope.spawn(|| rig.machine.run_check(Trigger::Manual));
        gate.wait_entered();
        rig.machine.window_closed();
        let after_close = rig.machine.phase();
        gate.release();
        after_close
    });

    assert_eq!(after_close, Phase::Checking);
    assert_eq!(rig.machine.phase(), up_to_date());
}

#[test]
fn a_manual_check_while_an_update_waits_only_shows_the_window() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    let waiting = rig.machine.phase();
    rig.events.lock().unwrap().clear();
    rig.script_check(Ok(CheckOutcome::UpToDate));

    rig.machine.run_check(Trigger::Manual);

    assert_eq!(rig.events(), [UpdateEvent::ShowWindow]);
    assert_eq!(rig.machine.phase(), waiting);
    assert_eq!(rig.checks_made(), 1, "no second check ran");
    rig.script_install(Ok(()));
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::Installed,
        "the offer survived the request"
    );
}

#[test]
fn an_automatic_check_while_an_update_waits_keeps_the_offer_when_nothing_is_new() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    let waiting = rig.machine.phase();
    rig.events.lock().unwrap().clear();
    rig.script_check(Ok(CheckOutcome::UpToDate));

    rig.machine.run_check(Trigger::Automatic);

    assert_eq!(rig.machine.phase(), waiting);
    assert!(rig.events().is_empty(), "{:?}", rig.events());
}

/// The daily check shows the window again for an update the user
/// postponed with "Later".
#[test]
fn an_automatic_check_finding_the_waiting_version_shows_the_window_again() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    rig.machine.window_closed();
    rig.events.lock().unwrap().clear();
    rig.offered("0.12.0");

    rig.machine.run_check(Trigger::Automatic);

    assert!(rig.events().contains(&UpdateEvent::ShowWindow));
    assert!(matches!(rig.machine.phase(), Phase::Available(_)));
}

/// An update is installing while a check that started before it
/// finishes. Only the time of the check's last write is recorded.
fn check_ends_during_an_install(end: Result<CheckOutcome, CheckError>) -> Rig {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    let check_gate = rig.gate_next_check();
    rig.script_check(end);
    let install_gate = rig.gate_next_install();
    rig.script_install(Ok(()));
    rig.events.lock().unwrap().clear();

    let (during, outcome) = std::thread::scope(|scope| {
        let check = scope.spawn(|| rig.machine.run_check(Trigger::Automatic));
        check_gate.wait_entered();
        let install = scope.spawn(|| rig.machine.install(Some("0.12.0")));
        install_gate.wait_entered();
        *rig.clock.lock().unwrap() += 100;
        check_gate.release();
        check.join().expect("the check did not panic");
        let during = (rig.machine.phase(), rig.events());
        install_gate.release();
        (during, install.join().expect("the install did not panic"))
    });

    assert_eq!(outcome, InstallOutcome::Installed);
    let (phase, events) = during;
    assert_eq!(
        phase,
        Phase::Downloading {
            version: "0.12.0".into(),
            downloaded: 0,
            total: None
        },
        "the check must not touch the phase of the install"
    );
    assert_eq!(
        events,
        [UpdateEvent::PhaseChanged(phase)],
        "only the install's own phase, and no window"
    );
    assert_eq!(
        *rig.backend.installed_versions.lock().unwrap(),
        [v("0.12.0")],
        "the install keeps the offer it started with"
    );
    rig
}

#[test]
fn a_found_update_during_an_install_changes_nothing_visible() {
    let rig = check_ends_during_an_install(Ok(CheckOutcome::Available(Box::new(offer(
        "0.13.0",
        Value::Null,
        None,
    )))));
    assert_eq!(
        rig.settings.get(UpdatesLastCheck::KEY),
        Some(json!(NOW_UNIX_SECONDS + 100))
    );
}

#[test]
fn a_check_without_news_during_an_install_changes_nothing_visible() {
    let rig = check_ends_during_an_install(Ok(CheckOutcome::UpToDate));
    assert_eq!(
        rig.settings.get(UpdatesLastCheck::KEY),
        Some(json!(NOW_UNIX_SECONDS + 100))
    );
}

#[test]
fn a_failed_check_during_an_install_changes_nothing_visible() {
    let rig = check_ends_during_an_install(Err(unreachable_feed()));
    assert_eq!(
        rig.settings.get(UpdatesLastCheck::KEY),
        Some(json!(NOW_UNIX_SECONDS))
    );
}

#[test]
fn skipping_during_a_download_is_ignored() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    let gate = rig.gate_next_install();
    rig.script_install(Ok(()));

    let during = std::thread::scope(|scope| {
        let install = scope.spawn(|| rig.machine.install(Some("0.12.0")));
        gate.wait_entered();
        rig.machine.skip("0.12.0");
        let during = rig.machine.phase();
        gate.release();
        install.join().expect("the install did not panic");
        during
    });

    assert!(matches!(during, Phase::Downloading { .. }), "{during:?}");
    assert_eq!(rig.settings.get(UpdatesSkippedVersion::KEY), None);
}

#[test]
fn a_panicking_check_ends_its_run() {
    let rig = rig();
    *rig.backend.panic_in_check.lock().unwrap() = true;

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.machine.run_check(Trigger::Manual);
    }));

    assert!(panicked.is_err(), "the panic reaches the caller");
    assert_ne!(rig.machine.phase(), Phase::Checking);
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(rig.machine.phase(), up_to_date());
}

/// Settings that hold the first read of the skipped version until the
/// test lets it go on, so a skip can land right after the read.
struct HoldsTheSkippedVersionRead {
    store: Arc<FileSettingsStore>,
    gate: Arc<Mutex<Option<Gate>>>,
}

impl SettingsStore for HoldsTheSkippedVersionRead {
    fn get(&self, key: &str) -> Option<Value> {
        let value = self.store.get(key);
        if key == UpdatesSkippedVersion::KEY {
            let gate = self.gate.lock().unwrap().take();
            if let Some(gate) = gate {
                gate.pass();
            }
        }
        value
    }

    fn set(&self, key: &str, value: Value) {
        self.store.set(key, value);
    }

    fn delete(&self, key: &str) -> bool {
        self.store.delete(key)
    }

    fn keys(&self) -> Vec<String> {
        self.store.keys()
    }

    fn entries(&self) -> Vec<(String, Value)> {
        self.store.entries()
    }

    fn save(&self) -> Result<(), torchsnap_base::settings::store::SettingsStoreError> {
        self.store.save()
    }

    fn announce(&self, key: &str, writer: Option<torchsnap_base::settings::WriteTag>) {
        self.store.announce(key, writer);
    }

    fn subscribe(
        &self,
    ) -> tokio::sync::broadcast::Receiver<torchsnap_base::settings::store::SettingChange> {
        self.store.subscribe()
    }
}

/// A skip that lands after an automatic check read the skipped
/// version and before the check ends: the check found the version the
/// user just skipped, and must not offer it again.
#[test]
fn a_skip_during_an_automatic_check_is_respected_by_its_end() {
    let slot = Arc::new(Mutex::new(None));
    let rig = rig_over({
        let slot = slot.clone();
        move |store| Arc::new(HoldsTheSkippedVersionRead { store, gate: slot })
    });
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    rig.offered("0.12.0");
    let (backend_side, gate) = gate();
    *slot.lock().unwrap() = Some(backend_side);

    let before = std::thread::scope(|scope| {
        scope.spawn(|| rig.machine.run_check(Trigger::Automatic));
        gate.wait_entered();
        rig.machine.skip("0.12.0");
        let before = rig.events().len();
        gate.release();
        before
    });

    assert_eq!(rig.machine.phase(), Phase::Idle);
    assert!(
        !rig.events()[before..].contains(&UpdateEvent::ShowWindow),
        "{:?}",
        rig.events()
    );
}

/// The window shows version 0.12.0; an automatic check replaces the
/// offer by 0.13.0 before the window has handled the change. A press
/// on Install or Skip means 0.12.0 and must not act on 0.13.0.
fn offer_replaced_behind_the_windows_back() -> Rig {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    rig.offered("0.13.0");
    rig.machine.run_check(Trigger::Automatic);
    assert!(
        matches!(rig.machine.phase(), Phase::Available(a) if a.version == "0.13.0"),
        "{:?}",
        rig.machine.phase()
    );
    rig
}

#[test]
fn an_install_for_a_replaced_offer_installs_nothing() {
    let rig = offer_replaced_behind_the_windows_back();
    rig.script_install(Ok(()));

    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall
    );

    assert!(rig.backend.installed_versions.lock().unwrap().is_empty());
    assert!(matches!(rig.machine.phase(), Phase::Available(_)));
}

#[test]
fn a_skip_for_a_replaced_offer_skips_nothing() {
    let rig = offer_replaced_behind_the_windows_back();

    rig.machine.skip("0.12.0");

    assert_eq!(rig.settings.get(UpdatesSkippedVersion::KEY), None);
    assert!(matches!(rig.machine.phase(), Phase::Available(_)));
}

/// Both threads press Install at the same time; the backend installs
/// once and the other press finds nothing to install.
#[test]
fn two_installs_at_once_run_the_backend_once() {
    for round in 0..100 {
        let rig = rig();
        rig.offered("0.12.0");
        rig.machine.run_check(Trigger::Automatic);
        rig.script_install(Ok(()));
        let start = std::sync::Barrier::new(2);

        let outcomes = std::thread::scope(|scope| {
            let press = || {
                start.wait();
                rig.machine.install(Some("0.12.0"))
            };
            let first = scope.spawn(press);
            let second = scope.spawn(press);
            [
                first.join().expect("no panic"),
                second.join().expect("no panic"),
            ]
        });

        assert_eq!(
            rig.backend.installed_versions.lock().unwrap().len(),
            1,
            "round {round}: {outcomes:?}"
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|o| **o == InstallOutcome::Installed)
                .count(),
            1,
            "round {round}: {outcomes:?}"
        );
    }
}

// ---- panics and callbacks that call back ----

#[test]
fn a_callback_that_changes_the_machine_panics_with_a_clear_message() {
    let rig = rig_observed(|event, machine| {
        if *event == UpdateEvent::PhaseChanged(Phase::Checking) {
            machine.window_closed();
        }
    });
    let machine = rig.machine.clone();
    let (done, outcome) = mpsc::channel();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            machine.run_check(Trigger::Manual);
        }));
        done.send(result.err().map(panic_text))
            .expect("the test waits for the answer");
    });

    let text = outcome
        .recv_timeout(Duration::from_secs(10))
        .expect("the call returned instead of deadlocking")
        .expect("the call panicked");

    assert!(text.contains("event callback"), "{text}");
}

#[test]
fn a_callback_that_panics_in_the_begin_step_does_not_strand_checking() {
    let armed = Arc::new(AtomicBool::new(true));
    let rig = rig_observed(move |event, _| {
        if *event == UpdateEvent::PhaseChanged(Phase::Checking)
            && armed.swap(false, Ordering::Relaxed)
        {
            panic!("scripted panic of the callback");
        }
    });

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.machine.run_check(Trigger::Manual);
    }));

    assert!(panicked.is_err());
    assert_ne!(rig.machine.phase(), Phase::Checking);
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(rig.machine.phase(), up_to_date());
}

#[test]
fn unwinding_out_of_a_check_announces_nothing() {
    let rig = rig();
    *rig.backend.panic_in_check.lock().unwrap() = true;

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.machine.run_check(Trigger::Manual);
    }));

    assert!(panicked.is_err());
    assert_eq!(
        rig.events(),
        [
            UpdateEvent::PhaseChanged(Phase::Checking),
            UpdateEvent::ShowWindow
        ],
        "a callback that panics too would abort the process"
    );
    assert!(matches!(
        rig.machine.phase(),
        Phase::Failed {
            step: FailedStep::Check,
            ..
        }
    ));
}

#[test]
fn a_panicking_install_ends_in_a_failure_the_window_can_retry() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    *rig.backend.panic_in_install.lock().unwrap() = true;

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.machine.install(Some("0.12.0"));
    }));

    assert!(panicked.is_err());
    assert!(
        matches!(
            rig.machine.phase(),
            Phase::Failed {
                step: FailedStep::Download,
                download_url: Some(_),
                ..
            }
        ),
        "{:?}",
        rig.machine.phase()
    );
    rig.script_install(Ok(()));
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::Installed,
        "Try Again installs the same offer"
    );
}

#[test]
fn a_panic_inside_a_transition_leaves_the_machine_usable() {
    let rig = rig();

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.machine
            .step(|_| -> ((), Effects) { panic!("scripted panic of a transition") });
    }));

    assert!(panicked.is_err());
    assert_eq!(rig.machine.phase(), Phase::Idle);
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(rig.machine.phase(), up_to_date());
}

/// The phase is stored before it is announced and the announcement
/// holds the order: while a listener runs, the machine's own lock is
/// free for it to read the phase and the announcement lock is taken.
#[test]
fn a_phase_is_stored_before_it_is_announced_under_the_announcement_lock() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let rig = rig_observed(move |event, machine| {
        if let UpdateEvent::PhaseChanged(announced) = event {
            sink.lock().unwrap().push((
                announced.clone(),
                machine.phase(),
                machine.announcing.try_lock().is_err(),
                machine.inner.try_lock().is_ok(),
            ));
        }
    });
    rig.script_check(Ok(CheckOutcome::UpToDate));

    rig.machine.run_check(Trigger::Manual);

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "Checking, then the result");
    for (announced, stored, announcing_held, machine_free) in seen.iter() {
        assert_eq!(announced, stored);
        assert!(announcing_held, "{announced:?}");
        assert!(machine_free, "{announced:?}");
    }
}

#[test]
fn install_walks_downloading_installing_then_relaunches_and_leaves_the_marker() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.events.lock().unwrap().clear();
    *rig.backend.progress.lock().unwrap() = vec![
        Progress::Downloading {
            downloaded: 50,
            total: Some(100),
        },
        Progress::Verifying,
        Progress::Installing,
    ];
    rig.script_install(Ok(()));

    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::Installed
    );

    assert_eq!(
        rig.phases(),
        [
            Phase::Downloading {
                version: "0.12.0".into(),
                downloaded: 0,
                total: None
            },
            Phase::Downloading {
                version: "0.12.0".into(),
                downloaded: 50,
                total: Some(100)
            },
            Phase::Installing {
                version: "0.12.0".into()
            },
        ]
    );
    assert_eq!(*rig.backend.relaunch_calls.lock().unwrap(), 1);
    assert_eq!(
        *rig.backend.installed_versions.lock().unwrap(),
        [v("0.12.0")]
    );
    assert!(marker::take(&rig.data_dir()));
}

#[test]
fn install_reports_download_progress_about_every_percent() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.events.lock().unwrap().clear();
    // One percent of 1 000 000 bytes is 10 000: the small chunks
    // stay below it, the last one jumps past it.
    *rig.backend.progress.lock().unwrap() = [1_u64, 2, 3, 4, 100]
        .into_iter()
        .map(|n| Progress::Downloading {
            downloaded: n * 1_000,
            total: Some(1_000_000),
        })
        .collect();
    rig.script_install(Ok(()));
    rig.machine.install(Some("0.12.0"));
    let downloaded: Vec<u64> = rig
        .phases()
        .into_iter()
        .filter_map(|p| match p {
            Phase::Downloading { downloaded, .. } => Some(downloaded),
            _ => None,
        })
        .collect();
    assert_eq!(downloaded, [0, 100_000]);
}

#[test]
fn a_failed_verification_shows_the_step_the_message_and_the_cause() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    let expected = InstallError::Verification("bad".into());
    rig.script_install(Err(InstallError::Verification("bad".into())));

    assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);

    let Phase::Failed {
        step,
        error,
        download_url,
    } = rig.machine.phase()
    else {
        panic!("expected a failure");
    };
    assert_eq!(download_url.as_deref(), Some(DOWNLOAD_URL));
    assert_eq!(step, FailedStep::Verify);
    assert_eq!(failure_sentence(&error), expected.sentence());
    assert_eq!(failure_detail(&error), expected.detail());
    assert!(failure_detail(&error).contains("bad"));
    assert_eq!(*rig.backend.relaunch_calls.lock().unwrap(), 0);
    assert!(!marker::take(&rig.data_dir()));
}

#[test]
fn a_failed_download_retries_the_install_for_the_same_offer() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Err(InstallError::Download {
        host: Some("github.com".into()),
        source: DownloadError::Transport("dns error".into()),
    }));
    rig.script_install(Ok(()));

    assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    assert!(matches!(
        rig.machine.phase(),
        Phase::Failed {
            step: FailedStep::Download,
            ..
        }
    ));
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::Installed
    );

    assert_eq!(rig.checks_made(), 1, "the retry did not check again");
    let versions = rig.backend.installed_versions.lock().unwrap().clone();
    assert_eq!(versions, [v("0.12.0"), v("0.12.0")]);
}

#[test]
fn a_failed_swap_retries_the_install_too() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Err(InstallError::Replace("Operation not permitted".into())));
    rig.script_install(Ok(()));
    assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::Installed
    );
}

#[test]
fn a_failed_check_leaves_nothing_to_install() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    // A failed download keeps the offer for "Try Again"; a check that
    // fails afterwards must not leave that offer installable.
    rig.script_install(Err(InstallError::Download {
        host: None,
        source: DownloadError::Transport("dns error".into()),
    }));
    assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    rig.script_check(Err(unreachable_feed()));
    rig.machine.run_check(Trigger::Manual);
    assert!(matches!(
        rig.machine.phase(),
        Phase::Failed {
            step: FailedStep::Check,
            ..
        }
    ));
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall
    );
}

#[test]
fn a_failed_relaunch_fails_the_install_after_the_swap() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Ok(()));
    rig.backend
        .relaunches
        .lock()
        .unwrap()
        .push_back(Err(InstallError::Relaunch("no open".into())));

    assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    let Phase::Failed {
        step,
        error,
        download_url,
    } = rig.machine.phase()
    else {
        panic!("expected a failure");
    };
    assert_eq!(download_url, None, "the new version is already in place");
    assert_eq!(step, FailedStep::Relaunch);
    let sentence = failure_sentence(&error);
    assert!(sentence.contains("could not restart"), "{sentence}");
    assert!(failure_detail(&error).contains("no open"));
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall,
        "the new bundle is in place, so there is nothing to retry"
    );
}

#[test]
fn nothing_installs_without_an_offer() {
    let rig = rig();
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall
    );
    assert_eq!(rig.machine.phase(), Phase::Idle);
}

#[test]
fn a_copy_that_cannot_replace_itself_does_not_install() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::Available(Box::new(offer(
        "0.12.0",
        Value::Null,
        Some(LocationProblem::DiskImage),
    )))));
    rig.machine.run_check(Trigger::Manual);
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall
    );
    assert!(rig.backend.installed_versions.lock().unwrap().is_empty());
}

#[test]
fn skip_stores_the_version_and_returns_to_idle() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.machine.skip("0.12.0");
    assert_eq!(rig.machine.phase(), Phase::Idle);
    assert_eq!(
        rig.settings.get(UpdatesSkippedVersion::KEY),
        Some(json!("0.12.0"))
    );
    assert_eq!(
        rig.machine.install(Some("0.12.0")),
        InstallOutcome::NothingToInstall
    );
}

/// The settings mirror in the app learns of the machine's writes only
/// through the store's announcements.
#[test]
fn a_check_and_a_skip_announce_their_keys() {
    let rig = rig();
    let mut announced = rig.settings.subscribe();
    rig.offered("0.12.0");

    rig.machine.run_check(Trigger::Manual);
    assert_eq!(
        announced.try_recv().expect("lastCheck announced"),
        torchsnap_base::settings::store::SettingChange {
            key: UpdatesLastCheck::KEY.to_string(),
            value: json!(NOW_UNIX_SECONDS),
            writer: None,
        }
    );

    rig.machine.skip("0.12.0");
    assert_eq!(
        announced.try_recv().expect("skippedVersion announced"),
        torchsnap_base::settings::store::SettingChange {
            key: UpdatesSkippedVersion::KEY.to_string(),
            value: json!("0.12.0"),
            writer: None,
        }
    );
}

#[test]
fn skip_without_an_offer_stores_nothing() {
    let rig = rig();
    rig.machine.skip("0.12.0");
    assert_eq!(rig.settings.get(UpdatesSkippedVersion::KEY), None);
}

#[test]
fn closing_the_window_keeps_an_offer_and_settles_a_result() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.machine.window_closed();
    assert!(matches!(rig.machine.phase(), Phase::Available(_)));

    rig.machine.skip("0.12.0");
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.run_check(Trigger::Manual);
    rig.machine.window_closed();
    assert_eq!(rig.machine.phase(), Phase::Idle);
}

#[test]
fn the_scheduler_needs_the_user_to_have_agreed() {
    let rig = rig();
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    rig.settings.set(UpdatesAutomaticChecks::KEY, json!(false));
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 0);
}

#[test]
fn the_scheduler_checks_when_due_and_waits_out_the_interval_after() {
    let rig = rig();
    rig.settings.set(UpdatesAutomaticChecks::KEY, json!(true));
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 1);

    *rig.clock.lock().unwrap() += 3600;
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 1);

    *rig.clock.lock().unwrap() += 24 * 3600;
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 2);
}

#[test]
fn the_scheduler_holds_back_for_an_hour_after_a_failure() {
    let rig = rig();
    rig.settings.set(UpdatesAutomaticChecks::KEY, json!(true));
    rig.script_check(Err(unreachable_feed()));
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);

    *rig.clock.lock().unwrap() += 15 * 60;
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 1);

    *rig.clock.lock().unwrap() += 45 * 60;
    rig.script_check(Ok(CheckOutcome::UpToDate));
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 2);
}

#[test]
fn a_stored_last_check_postpones_the_first_scheduled_check() {
    let rig = rig();
    rig.settings.set(UpdatesAutomaticChecks::KEY, json!(true));
    rig.settings
        .set(UpdatesLastCheck::KEY, json!(NOW_UNIX_SECONDS - 3600));
    rig.machine.check_if_due(schedule::CHECK_INTERVAL);
    assert_eq!(rig.checks_made(), 0);
}

// ---- console threads ----

/// The records `body` wrote, of the level `level`.
fn records_of_level(
    level: log::Level,
    body: impl FnOnce(),
) -> Vec<torchsnap_test_support::log_capture::Captured> {
    torchsnap_test_support::log_capture::capture(body)
        .into_iter()
        .filter(|record| record.level == level)
        .collect()
}

#[test]
fn a_check_that_finds_an_update_says_so_in_the_thread_of_that_update() {
    let rig = rig();
    rig.offered("0.12.0");

    let records = records_of_level(log::Level::Info, || rig.machine.run_check(Trigger::Manual));

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Checked for updates: found version 0.12.0"
    );
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

#[test]
fn a_check_that_finds_nothing_names_the_running_version_and_no_thread() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));

    let records = torchsnap_test_support::log_capture::capture(|| {
        rig.machine.run_check(Trigger::Manual);
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Info);
    assert_eq!(
        records[0].message,
        "Checked for updates: 0.11.1 is the newest"
    );
    assert_eq!(
        records[0].fields,
        [("version".to_owned(), "0.11.1".to_owned())]
    );
    assert!(records[0].threads.is_empty());
}

#[test]
fn a_failed_check_has_no_version_and_so_no_thread() {
    let rig = rig();
    rig.script_check(Err(unreachable_feed()));

    let records = records_of_level(log::Level::Error, || rig.machine.run_check(Trigger::Manual));

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Could not check for updates: the update feed is unreachable: the transfer failed: dns"
    );
    assert_eq!(
        records[0].fields,
        [(
            "reason".to_owned(),
            "the update feed is unreachable: the transfer failed: dns".to_owned()
        )]
    );
    assert!(records[0].threads.is_empty());
}

#[test]
fn a_successful_install_ends_with_the_restart_in_the_thread_of_its_update() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Ok(()));

    let records = records_of_level(log::Level::Info, || {
        assert_eq!(
            rig.machine.install(Some("0.12.0")),
            InstallOutcome::Installed
        );
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Installed the update; restarting to finish it, version 0.12.0"
    );
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

#[test]
fn a_failed_install_is_in_the_thread_of_its_update_and_has_no_restart() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Err(InstallError::Verification("bad".into())));

    let records = torchsnap_test_support::log_capture::capture(|| {
        assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Error);
    assert_eq!(
        records[0].message,
        "Could not install the update to 0.12.0: the update could not be verified: bad"
    );
    assert!(
        records[0].fields.contains(&(
            "reason".to_owned(),
            "the update could not be verified: bad".to_owned()
        )),
        "{records:?}"
    );
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

// The error of a place the app cannot be replaced in has no cause of its
// own, and its sentence is what says why.
#[test]
fn a_failed_install_over_the_place_of_the_app_records_why() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Err(InstallError::Location(LocationProblem::DiskImage)));

    let records = records_of_level(log::Level::Error, || {
        assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        format!(
            "Could not install the update to 0.12.0: {}",
            LocationProblem::DiskImage.message()
        )
    );
    assert!(!records[0].message.contains('\n'), "{}", records[0].message);
}

#[test]
fn a_failed_relaunch_is_a_failed_install_in_the_thread_of_its_update() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Ok(()));
    rig.backend
        .relaunches
        .lock()
        .unwrap()
        .push_back(Err(InstallError::Relaunch("no helper".into())));

    let records = torchsnap_test_support::log_capture::capture(|| {
        assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
    });

    let messages: Vec<_> = records.iter().map(|r| r.message.as_str()).collect();
    assert_eq!(messages.len(), 1, "no restart was announced: {messages:?}");
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

#[test]
fn the_warning_about_a_marker_that_cannot_be_written_is_in_the_thread_of_its_update() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    rig.script_install(Ok(()));
    // A file where the data directory belongs makes the marker unwritable.
    std::fs::write(rig.data_dir(), b"").expect("blocks the data directory");

    let records = records_of_level(log::Level::Warn, || {
        rig.machine.install(Some("0.12.0"));
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert!(records[0].message.contains("show-launcher marker"));
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

#[test]
fn an_install_that_stopped_unexpectedly_is_in_the_thread_of_its_update() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Automatic);
    *rig.backend.panic_in_install.lock().unwrap() = true;

    let records = records_of_level(log::Level::Error, || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rig.machine.install(Some("0.12.0"));
        }))
        .expect_err("the install panics");
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Could not finish installing the update: it stopped unexpectedly"
    );
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

#[cfg(unix)]
#[test]
fn a_skip_that_cannot_be_saved_warns_in_the_thread_of_the_skipped_update() {
    let rig = rig();
    rig.offered("0.12.0");
    rig.machine.run_check(Trigger::Manual);
    let _read_only = torchsnap_test_support::ReadOnlyDir::new(rig.dir.path().to_path_buf());

    let records = records_of_level(log::Level::Warn, || rig.machine.skip("0.12.0"));

    assert_eq!(records.len(), 1, "{records:?}");
    assert!(
        records[0]
            .message
            .starts_with("Could not save updates.skipped_version")
    );
    assert_eq!(records[0].threads, ["update:0.12.0"]);
}

#[cfg(unix)]
#[test]
fn a_last_check_that_cannot_be_saved_warns_in_no_thread() {
    let rig = rig();
    rig.script_check(Ok(CheckOutcome::UpToDate));
    let _read_only = torchsnap_test_support::ReadOnlyDir::new(rig.dir.path().to_path_buf());

    let records = records_of_level(log::Level::Warn, || rig.machine.run_check(Trigger::Manual));

    assert_eq!(records.len(), 1, "{records:?}");
    assert!(
        records[0]
            .message
            .starts_with("Could not save updates.last_check")
    );
    assert!(records[0].threads.is_empty());
}
