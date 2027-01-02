// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fakes for the update model: a scripted `UpdateBackend` that drives
//! core's real state machine, and a scripted `UpdatePort` for tests of
//! the model alone.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::stream::BoxStream;
use semver::Version;
use torchsnap_updates::backend::{
    CheckContext, CheckError, CheckOutcome, InstallError, Offer, Progress, UpdateBackend,
};
use torchsnap_updates::feed::Target;
use torchsnap_updates::state::{InstallOutcome, Phase, Trigger, UpdateEvent};

use crate::ports::update::UpdatePort;

// =========================================================
// FakeBackend
// =========================================================

#[derive(Default)]
struct BackendState {
    checks: VecDeque<Result<CheckOutcome, CheckError>>,
    install: Option<Result<(), InstallError>>,
    relaunch: Option<Result<(), InstallError>>,
    progress: Vec<Progress>,
    calls: Vec<String>,
}

/// An `UpdateBackend` that answers from a script and records its calls.
/// An unscripted check finds nothing new, an unscripted install and
/// relaunch succeed. A scripted install or relaunch answers once, as its
/// error cannot be cloned.
#[derive(Default)]
pub struct FakeBackend {
    state: Mutex<BackendState>,
}

impl FakeBackend {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn lock(&self) -> MutexGuard<'_, BackendState> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The next check answers `outcome`.
    pub fn push_check(&self, outcome: Result<CheckOutcome, CheckError>) {
        self.lock().checks.push_back(outcome);
    }

    /// The install reports `progress` and then ends with `result`.
    pub fn script_install(&self, progress: Vec<Progress>, result: Result<(), InstallError>) {
        let mut state = self.lock();
        state.progress = progress;
        state.install = Some(result);
    }

    pub fn script_relaunch(&self, result: Result<(), InstallError>) {
        self.lock().relaunch = Some(result);
    }

    /// `check`, `install 0.17.0` and `relaunch`, in call order.
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }
}

impl UpdateBackend for FakeBackend {
    fn check(&self, _context: &CheckContext) -> Result<CheckOutcome, CheckError> {
        let mut state = self.lock();
        state.calls.push("check".into());
        state
            .checks
            .pop_front()
            .unwrap_or(Ok(CheckOutcome::UpToDate))
    }

    fn install(&self, offer: &Offer, progress: &dyn Fn(Progress)) -> Result<(), InstallError> {
        let (steps, result) = {
            let mut state = self.lock();
            state.calls.push(format!("install {}", offer.version));
            (
                state.progress.clone(),
                state.install.take().unwrap_or(Ok(())),
            )
        };
        for step in steps {
            progress(step);
        }
        result
    }

    fn relaunch(&self) -> Result<(), InstallError> {
        let mut state = self.lock();
        state.calls.push("relaunch".into());
        state.relaunch.take().unwrap_or(Ok(()))
    }
}

/// A release the fake backend offers.
pub fn offer(version: &str) -> Offer {
    Offer::new(
        Version::parse(version).expect("a test version is semver"),
        Some(format!("Notes of {version}")),
        None,
        serde_json::Value::Null,
        None,
        "https://example.invalid/Torchsnap.dmg".to_string(),
        Target {
            url: "https://example.invalid/Torchsnap.app.tar.gz"
                .parse()
                .expect("the test URL is valid"),
            signature: String::new(),
        },
    )
}

// =========================================================
// FakeUpdate
// =========================================================

#[derive(Default)]
struct PortState {
    phase: Option<Phase>,
    calls: Vec<String>,
    /// The version each `install` and `skip` named, in call order.
    versions: Vec<Option<String>>,
    install_outcome: Option<InstallOutcome>,
    subscribers: Vec<mpsc::UnboundedSender<UpdateEvent>>,
}

/// A scripted `UpdatePort`: the phase is what a test sets, and every call
/// is recorded. `check`, `skip` and `install` change nothing by
/// themselves; a test announces the phase the real machine would reach.
#[derive(Default)]
pub struct FakeUpdate {
    state: Mutex<PortState>,
}

impl FakeUpdate {
    pub fn new(phase: Phase) -> Arc<Self> {
        let fake = Self::default();
        fake.lock().phase = Some(phase);
        Arc::new(fake)
    }

    fn lock(&self) -> MutexGuard<'_, PortState> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The machine reached `phase`; announces it.
    pub fn announce_phase(&self, phase: Phase) {
        self.set_phase_silently(phase.clone());
        self.send(UpdateEvent::PhaseChanged(phase));
    }

    /// Like [`Self::announce_phase`], without the announcement: what a
    /// lost one leaves behind.
    pub fn set_phase_silently(&self, phase: Phase) {
        self.lock().phase = Some(phase);
    }

    /// The machine asks for the update window.
    pub fn announce_show_window(&self) {
        self.send(UpdateEvent::ShowWindow);
    }

    /// Tells the subscribers a lag swallowed announcements.
    pub fn lag(&self) {
        let phase = self.phase();
        self.send(UpdateEvent::PhaseChanged(phase));
    }

    fn send(&self, event: UpdateEvent) {
        let subscribers = self.lock().subscribers.clone();
        for subscriber in subscribers {
            torchsnap_base::best_effort::discard(
                subscriber.unbounded_send(event.clone()),
                "the receiver may be gone",
            );
        }
    }

    /// What the next `install` returns.
    pub fn set_install_outcome(&self, outcome: InstallOutcome) {
        self.lock().install_outcome = Some(outcome);
    }

    /// `check Manual`, `install`, `skip`, `window_closed` and
    /// `check_if_due 86400` as called.
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    /// The version each `install` and `skip` named, in call order.
    pub fn versions(&self) -> Vec<Option<String>> {
        self.lock().versions.clone()
    }

    /// How many subscribers still listen.
    pub fn listening(&self) -> usize {
        self.lock()
            .subscribers
            .iter()
            .filter(|subscriber| !subscriber.is_closed())
            .count()
    }
}

impl UpdatePort for FakeUpdate {
    fn phase(&self) -> Phase {
        self.lock().phase.clone().unwrap_or(Phase::Idle)
    }

    fn changes(&self) -> BoxStream<'static, UpdateEvent> {
        let (sender, receiver) = mpsc::unbounded();
        self.lock().subscribers.push(sender);
        receiver.boxed()
    }

    fn check(&self, trigger: Trigger) {
        self.lock().calls.push(format!("check {trigger:?}"));
    }

    fn install(&self, version: Option<&str>) -> InstallOutcome {
        let mut state = self.lock();
        state.calls.push("install".into());
        state.versions.push(version.map(str::to_owned));
        state
            .install_outcome
            .unwrap_or(InstallOutcome::NothingToInstall)
    }

    fn skip(&self, version: &str) {
        let mut state = self.lock();
        state.calls.push("skip".into());
        state.versions.push(Some(version.to_owned()));
    }

    fn window_closed(&self) {
        self.lock().calls.push("window_closed".into());
    }

    fn check_if_due(&self, interval: Duration) {
        self.lock()
            .calls
            .push(format!("check_if_due {}", interval.as_secs()));
    }
}

// =========================================================
// The process-wide model over a fake
// =========================================================

/// Installs the process-wide `UpdateModel` over `fake`, with blocking
/// calls on the test executor and a quit that does nothing. Tests of
/// windows use it, since windows may not import the bridge.
pub fn install_model(fake: &Arc<FakeUpdate>, cx: &mut gpui::App) {
    let port: Arc<dyn UpdatePort> = fake.clone();
    let settings = crate::test_support::settings::settings_model(
        crate::test_support::settings::FakeSettings::new([]),
        cx,
    );
    crate::app::update::init_with(
        port,
        settings,
        crate::bridge::call::BlockingPool::TEST_EXECUTOR,
        |_| {},
        cx,
    );
}
