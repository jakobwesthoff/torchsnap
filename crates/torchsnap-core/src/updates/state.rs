// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The update state machine
//
// One machine, `UpdateMachine`, serves both ways a check starts:
//
// - Manual: the tray's "Check for Updates..." or the Settings button.
//   Opens the update window at once and reports every outcome there,
//   including "up to date" and errors. Ignores a skipped version.
// - Automatic: the scheduler, when `updates.automaticChecks` is on.
//   Opens the window only when an update is found that the user did
//   not skip; failures are only logged.
//
// "Later" closes the window and leaves the found update in memory; the
// tray item then names it until it is installed or skipped. Nothing of
// that survives a restart: the next check finds it again.
//
// Requests overlap, because the tray, the Settings button, the update
// window, the control API and the scheduler call in from different
// threads. The machine answers each overlap itself, so every entry point
// behaves alike:
//
// - A manual request during an automatic check takes the run over: the
//   window shows "Checking" and its result.
// - A manual request while an update waits or installs only brings the
//   window up; it never starts a check that would replace the offer.
// - The first install request claims the offer; a second one finds
//   nothing to install.
// - A check that ends while an update installs records the time of the
//   check and changes nothing else.
//
// Every change of the phase happens in `UpdateMachine::step`: the
// transition, the new phase and the announcement of it are one unit, so
// the announcements reach the app in the order the machine took them.
//
// The machine asks an `UpdateBackend` for checks and installs and never
// touches the network or the bundle itself. Every method that calls the
// backend blocks, so callers run it off the main thread. What the app
// has to do on a change (show a phase, open the window) reaches it as
// `UpdateEvent`s from the `events` callback.
//
// The decisions are small pure functions next to the code that uses
// them, so the tests cover them without a backend.
// =========================================================

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use semver::Version;
use serde_json::Value;

pub use super::backend::FailedStep;
use crate::error::SharedError;

use super::backend::{CheckContext, CheckOutcome, Offer, Progress, UpdateBackend};
use super::location::LocationProblem;
use super::release_notes::{self, ReleaseNotes};
use super::{marker, schedule};
use crate::settings::store::SettingsStore;

// =========================================================
// Settings and fixed values
// =========================================================

/// `true` or `false` once the user answered in the welcome window or
/// flipped the switch in Settings. Missing means no automatic checks.
/// The one definition of this key; the welcome window reads it from here.
pub const AUTOMATIC_CHECKS_KEY: &str = "updates.automaticChecks";
/// Unix seconds of the last successful check, manual or automatic.
pub const LAST_CHECK_KEY: &str = "updates.lastCheck";
/// Version the user chose "Skip This Version" for.
pub const SKIPPED_VERSION_KEY: &str = "updates.skippedVersion";

/// Where the update window sends users whose copy cannot update itself.
pub const DOWNLOAD_URL: &str =
    "https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg";

/// Text of the tray item while no update waits.
pub const TRAY_CHECK_TEXT: &str = "Check for Updates...";

// =========================================================
// Phase
// =========================================================

/// What the update window shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate {
        installed: String,
    },
    Available(Available),
    /// A newer release exists, but this Mac's macOS is too old for it.
    Unsupported {
        version: String,
        /// The macOS version the release needs, as "14.0".
        needs_macos: String,
    },
    Downloading {
        version: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Installing {
        version: String,
    },
    Failed {
        /// Where the update stopped.
        step: FailedStep,
        /// The failure: a `CheckError` or an `InstallError` is its root.
        /// The window words it with [`super::failure_sentence`] and
        /// copies [`super::failure_detail`].
        error: SharedError,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Available {
    pub installed: String,
    pub version: String,
    /// Every release between the installed and the offered version.
    pub releases: Vec<ReleaseNotes>,
    /// Gadget installs and uninstalls the restart will also apply.
    pub pending_gadget_changes: usize,
    /// Set when this copy cannot replace itself; the window then offers
    /// `download_url` instead of installing.
    pub location_problem: Option<LocationProblem>,
    pub download_url: String,
}

/// What the app learns from the machine.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateEvent {
    /// The phase changed to this one. The tray text follows from
    /// [`tray_text`].
    PhaseChanged(Phase),
    /// The update window should open or come to the front.
    ShowWindow,
}

/// Who started a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    Automatic,
}

/// How [`UpdateMachine::install`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    /// There was no update to install in the current phase.
    NothingToInstall,
    /// The new bundle is in place and the relaunch is arranged. The
    /// caller quits the app now.
    Installed,
    /// The phase is `Failed`, with the reason.
    Failed,
}

// =========================================================
// Transitions
// =========================================================

/// The state transitions, free of the backend and the settings so the
/// tests drive them directly.
///
/// The transitions do not change `phase` themselves: they return
/// [`Effects`], and the machine applies the new phase, which also tells
/// the app.
struct Inner {
    phase: Phase,
    /// The offer behind `Phase::Available`, needed to install it.
    update: Option<Offer>,
    /// Last failed check in this process, for the retry floor.
    last_failure: Option<i64>,
    /// The version "Skip This Version" was pressed for in this process.
    /// The settings hold it across restarts, but they are written after
    /// the transition, so a check that ends in between would still see
    /// the old value there.
    skipped: Option<String>,
    /// Who the running check reports to, if one runs. A manual request
    /// during an automatic check turns it into a manual one, so its end
    /// is shown in the window.
    check: Option<Trigger>,
}

/// How a check against the feed ended.
enum CheckEnd {
    Found {
        offer: Box<Offer>,
        available: Box<Available>,
    },
    NothingNew {
        installed: String,
    },
    Unsupported {
        version: String,
        needs_macos: String,
    },
    Failed(SharedError),
}

/// What a transition asks of the machine. The machine stores the phase
/// and announces it and the window request in one step. Writing the time
/// of the last check to the settings follows afterwards, off the lock, as
/// it touches the disk.
#[derive(Debug, Default, PartialEq)]
struct Effects {
    phase: Option<Phase>,
    record_last_check: bool,
    show_window: bool,
}

/// How [`Inner::begin_check`] answered a request for a check.
#[derive(Debug, PartialEq)]
enum Begin {
    /// The caller runs the check against the backend.
    Started(Effects),
    /// No new check starts: the request joined the running one, or only
    /// asks for the window.
    Declined(Effects),
}

impl Inner {
    fn new() -> Self {
        Self {
            phase: Phase::Idle,
            update: None,
            last_failure: None,
            skipped: None,
            check: None,
        }
    }

    /// Answer a request for a check. A manual request always ends up
    /// with the window; an automatic one stays silent when it cannot run.
    fn begin_check(&mut self, trigger: Trigger) -> Begin {
        let manual = trigger == Trigger::Manual;
        let window_only = Effects {
            show_window: manual,
            ..Effects::default()
        };
        // A check now would replace the offer the user is looking at, or
        // race the install of it.
        if installing(&self.phase) || (manual && matches!(self.phase, Phase::Available(_))) {
            return Begin::Declined(window_only);
        }
        match self.check {
            Some(Trigger::Automatic) if manual => {
                self.check = Some(Trigger::Manual);
                Begin::Declined(Effects {
                    phase: Some(Phase::Checking),
                    show_window: true,
                    ..Effects::default()
                })
            }
            Some(_) => Begin::Declined(window_only),
            None => {
                self.check = Some(trigger);
                Begin::Started(match trigger {
                    Trigger::Manual => Effects {
                        phase: Some(Phase::Checking),
                        show_window: true,
                        ..Effects::default()
                    },
                    Trigger::Automatic => Effects::default(),
                })
            }
        }
    }

    /// Apply the outcome of the running check. `stored_skip` is the
    /// skipped version the settings held when the check ended.
    fn finish_check(&mut self, end: CheckEnd, stored_skip: Option<&str>, now: i64) -> Effects {
        let skipped = self.skipped.as_deref().or(stored_skip);
        let trigger = self.check.take().expect("a check ends only after it began");
        let manual = trigger == Trigger::Manual;
        // An install owns the phase and the offer from its claim on. The
        // check still tells when the feed was last reached or not.
        if installing(&self.phase) {
            return match end {
                CheckEnd::Failed(_) => {
                    self.last_failure = Some(now);
                    Effects::default()
                }
                _ => {
                    self.last_failure = None;
                    Effects {
                        record_last_check: true,
                        ..Effects::default()
                    }
                }
            };
        }
        match end {
            CheckEnd::Found { offer, available } => {
                self.last_failure = None;
                if !offers(trigger, &available.version, skipped) {
                    return Effects {
                        record_last_check: true,
                        ..Effects::default()
                    };
                }
                self.update = Some(*offer);
                Effects {
                    phase: Some(Phase::Available(*available)),
                    record_last_check: true,
                    show_window: true,
                }
            }
            CheckEnd::NothingNew { installed } => {
                self.last_failure = None;
                Effects {
                    phase: manual.then_some(Phase::UpToDate { installed }),
                    record_last_check: true,
                    show_window: false,
                }
            }
            CheckEnd::Unsupported {
                version,
                needs_macos,
            } => {
                self.last_failure = None;
                Effects {
                    phase: manual.then_some(Phase::Unsupported {
                        version,
                        needs_macos,
                    }),
                    record_last_check: true,
                    show_window: false,
                }
            }
            CheckEnd::Failed(error) => {
                self.last_failure = Some(now);
                Effects {
                    phase: manual.then_some(Phase::Failed {
                        step: FailedStep::Check,
                        error,
                    }),
                    ..Effects::default()
                }
            }
        }
    }

    /// Take the update to install, if the phase allows installing or a
    /// failed install step left the offer for a retry. `version` is the
    /// one the user pressed Install for; a newer offer that replaced it in
    /// the meantime is not installed unseen. `None` takes the offer as it
    /// is, for a retry whose window shows no version. The effects carry the
    /// `Downloading` phase, which stops every later request from taking
    /// the same offer once the caller applies them.
    fn claim_install(&mut self, version: Option<&str>) -> Option<(Offer, Effects)> {
        if !(installable(&self.phase) || retryable(&self.phase)) {
            return None;
        }
        let offer = self.update.clone()?;
        if version.is_some_and(|version| offer.version.to_string() != version) {
            return None;
        }
        let effects = Effects {
            phase: Some(Phase::Downloading {
                version: offer.version.to_string(),
                downloaded: 0,
                total: None,
            }),
            ..Effects::default()
        };
        Some((offer, effects))
    }

    /// Store what a transition asked for.
    fn apply(&mut self, effects: &Effects) {
        if let Some(phase) = &effects.phase {
            self.phase = phase.clone();
        }
    }

    /// Forget the offered update; returns its version for the skip list.
    /// Only the offer that waits can be skipped, and only by the version
    /// the user saw: any other request is a stale click.
    fn skip(&mut self, version: &str) -> Option<String> {
        let target = skip_target(&self.phase).filter(|target| target == version)?;
        self.update = None;
        self.skipped = Some(target.clone());
        Some(target)
    }

    /// A failed install keeps the offer when "Try Again" can run the
    /// install again; otherwise the next check fetches a new one.
    fn install_failed(&mut self, step: FailedStep) {
        if !step.retries_install() {
            self.update = None;
        }
    }
}

/// Whether an install holds the phase.
fn installing(phase: &Phase) -> bool {
    matches!(phase, Phase::Downloading { .. } | Phase::Installing { .. })
}

/// Whether a found update is offered. Automatic checks keep quiet about
/// a skipped version; a manual check shows it anyway, so "Check for
/// Updates" never claims "up to date" while a newer version exists.
fn offers(trigger: Trigger, version: &str, skipped: Option<&str>) -> bool {
    trigger == Trigger::Manual || skipped != Some(version)
}

/// Only an offered update in a place that can be updated installs.
fn installable(phase: &Phase) -> bool {
    matches!(phase, Phase::Available(available) if available.location_problem.is_none())
}

/// A failure in a step that "Try Again" runs again for the same offer.
fn retryable(phase: &Phase) -> bool {
    matches!(phase, Phase::Failed { step, .. } if step.retries_install())
}

/// The version "Skip This Version" applies to.
fn skip_target(phase: &Phase) -> Option<String> {
    match phase {
        Phase::Available(available) => Some(available.version.clone()),
        _ => None,
    }
}

/// Closing the window after "up to date" or an error returns to idle;
/// an offered update keeps its phase, which is what "Later" means, and
/// so does one that is installing. A running check keeps its phase too:
/// its end sets the result, and an idle phase would hide that a check
/// runs.
fn settles_on_close(phase: &Phase) -> bool {
    !matches!(phase, Phase::Available(_) | Phase::Checking) && !installing(phase)
}

/// Only an explicit `true` turns automatic checks on; a missing or
/// malformed value means the user has not agreed.
pub fn automatic_checks_enabled(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

/// Download progress is reported about every percent, or every 256 KiB
/// when the server sends no length; the backend reports every network
/// chunk.
fn progress_step(total: Option<u64>) -> u64 {
    total.map_or(256 * 1024, |total| (total / 100).max(1))
}

/// The tray item names an update that waits after "Later".
pub fn tray_text(phase: &Phase) -> String {
    match phase {
        Phase::Available(available) => format!("Update to {}...", available.version),
        _ => TRAY_CHECK_TEXT.to_string(),
    }
}

/// Everything the update window shows about a found update.
fn available_from_offer(
    installed: &Version,
    offer: &Offer,
    pending_gadget_changes: usize,
) -> Available {
    Available {
        installed: installed.to_string(),
        version: offer.version.to_string(),
        releases: release_notes::notes_between(
            &offer.feed,
            installed,
            &offer.version,
            offer.notes.as_deref(),
        ),
        pending_gadget_changes,
        location_problem: offer.location_problem,
        download_url: DOWNLOAD_URL.to_string(),
    }
}

/// "14.0", or "14.2.1" when the patch level matters.
fn format_macos(version: (u32, u32, u32)) -> String {
    match version {
        (major, minor, 0) => format!("{major}.{minor}"),
        (major, minor, patch) => format!("{major}.{minor}.{patch}"),
    }
}

// =========================================================
// The machine
// =========================================================

/// What [`UpdateMachine`] needs from the app.
pub struct UpdateConfig {
    pub backend: Arc<dyn UpdateBackend>,
    pub settings: Arc<dyn SettingsStore>,
    /// Where the "show launcher" marker goes.
    pub data_dir: PathBuf,
    pub context: CheckContext,
    /// Gadget installs and uninstalls the restart will also apply.
    pub pending_gadget_changes: Box<dyn Fn() -> usize + Send + Sync>,
    /// Unix seconds.
    pub now: Box<dyn Fn() -> i64 + Send + Sync>,
    /// Called in the order the machine took its phases, while the machine
    /// holds its announcement lock. It may read the machine (`phase`); a
    /// call of a method that changes it panics, as it would wait for that
    /// lock for good.
    pub events: Box<dyn Fn(UpdateEvent) + Send + Sync>,
}

impl UpdateConfig {
    /// No pending gadget changes, the system clock and no listener.
    pub fn new(
        backend: Arc<dyn UpdateBackend>,
        settings: Arc<dyn SettingsStore>,
        data_dir: PathBuf,
        context: CheckContext,
    ) -> Self {
        Self {
            backend,
            settings,
            data_dir,
            context,
            pending_gadget_changes: Box::new(|| 0),
            now: Box::new(|| chrono::Utc::now().timestamp()),
            events: Box::new(|_| {}),
        }
    }
}

pub struct UpdateMachine {
    inner: Mutex<Inner>,
    /// Held from the moment a transition starts until its events are out,
    /// so two threads cannot store their phases in one order and announce
    /// them in the other. Taken before `inner`, never the other way round.
    announcing: Mutex<()>,
    config: UpdateConfig,
}

impl UpdateMachine {
    pub fn new(config: UpdateConfig) -> Self {
        Self {
            inner: Mutex::new(Inner::new()),
            announcing: Mutex::new(()),
            config,
        }
    }

    /// The transitions change plain values and never leave one half
    /// written, so a panic that poisoned the lock leaves nothing to
    /// distrust.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The phase for a window that opens or reloads.
    pub fn phase(&self) -> Phase {
        self.lock().phase.clone()
    }

    /// Run one transition and announce what it did. The phase is stored
    /// inside the lock the transition ran under; the events go out before
    /// the next transition can start. The settings are written by the
    /// callers afterwards, from the result, so a thread that only closes
    /// the window never waits for the disk.
    ///
    /// A thread that unwinds stores its transition and announces nothing:
    /// a listener that panics too, while the thread already panics, would
    /// abort the process.
    fn step<R>(&self, transition: impl FnOnce(&mut Inner) -> (R, Effects)) -> R {
        let machine = std::ptr::from_ref(self).addr();
        assert!(
            ANNOUNCING_FOR.get() != machine,
            "an event callback called a method of the update machine that changes it; \
             a callback may only read the machine (`phase`)"
        );
        // The lock guards no data, so a panic of an `events` callback
        // that poisoned it leaves nothing to distrust.
        let _announcing = self
            .announcing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (result, effects) = {
            let mut inner = self.lock();
            let (result, effects) = transition(&mut inner);
            inner.apply(&effects);
            (result, effects)
        };
        if std::thread::panicking() {
            return result;
        }
        let _in_callback = InCallback::enter(machine);
        if let Some(phase) = effects.phase {
            (self.config.events)(UpdateEvent::PhaseChanged(phase));
        }
        if effects.show_window {
            (self.config.events)(UpdateEvent::ShowWindow);
        }
        result
    }

    fn set_phase(&self, phase: Phase) {
        self.step(|_| {
            (
                (),
                Effects {
                    phase: Some(phase),
                    ..Effects::default()
                },
            )
        });
    }

    // ---- checking ----

    /// Run one check against the backend and apply its outcome. A request
    /// that cannot start a check (one runs, an update waits or installs)
    /// returns at once, after asking for the window when it is manual.
    pub fn run_check(&self, trigger: Trigger) {
        // The guard exists before the begin step: a listener that panics
        // in it, or the backend call below, must not leave a run open and
        // the window on "Checking".
        let started = Cell::new(false);
        let began_at = (self.config.now)();
        let mut open_run = RunGuard::new(&started, || self.abandon_check(began_at));
        self.step(|inner| match inner.begin_check(trigger) {
            Begin::Started(effects) => {
                started.set(true);
                ((), effects)
            }
            Begin::Declined(effects) => ((), effects),
        });
        if !started.get() {
            return;
        }

        let end = match self.config.backend.check(&self.config.context) {
            Ok(CheckOutcome::Available(offer)) => CheckEnd::Found {
                available: Box::new(available_from_offer(
                    &self.config.context.installed,
                    &offer,
                    (self.config.pending_gadget_changes)(),
                )),
                offer: Box::new(offer),
            },
            Ok(CheckOutcome::UpToDate) => CheckEnd::NothingNew {
                installed: self.config.context.installed.to_string(),
            },
            Ok(CheckOutcome::Unsupported { version, needs }) => CheckEnd::Unsupported {
                version: version.to_string(),
                needs_macos: format_macos(needs),
            },
            Err(e) => {
                log::error!("update check failed: {}", e.detail());
                CheckEnd::Failed(SharedError::new(e))
            }
        };
        let skipped = self.skipped_version();
        let now = (self.config.now)();
        // From here the run ends below. A panic out of this step must not
        // make the guard end it a second time while the stack unwinds.
        open_run.close();
        self.end_check(end, skipped.as_deref(), now);
    }

    /// End the check that stopped without an answer.
    fn abandon_check(&self, now: i64) {
        log::error!("the update check stopped unexpectedly");
        let error = SharedError::from(anyhow::anyhow!("the update check stopped unexpectedly"));
        self.end_check(CheckEnd::Failed(error), None, now);
    }

    /// End the install that stopped without an answer, in a failure the
    /// window can retry for the same offer.
    fn abandon_install(&self) {
        log::error!("the update install stopped unexpectedly");
        let failed = Phase::Failed {
            step: FailedStep::Download,
            error: SharedError::from(anyhow::anyhow!("the update install stopped unexpectedly")),
        };
        self.step(|inner| {
            inner.install_failed(FailedStep::Download);
            (
                (),
                Effects {
                    phase: Some(failed),
                    ..Effects::default()
                },
            )
        });
    }

    /// End the running check with `end` and remember a successful one.
    fn end_check(&self, end: CheckEnd, skipped: Option<&str>, now: i64) {
        let record = self.step(|inner| {
            let effects = inner.finish_check(end, skipped, now);
            (effects.record_last_check, effects)
        });
        if record {
            self.store(LAST_CHECK_KEY, now.into());
        }
    }

    // ---- window actions ----

    /// Download and install the offered update, or run the install again
    /// for the same offer after a failed install step. `version` is the
    /// one the caller shows: when another offer replaced it, nothing
    /// installs. `None` is for a retry whose window shows no version. The
    /// caller quits the app on [`InstallOutcome::Installed`].
    pub fn install(&self, version: Option<&str>) -> InstallOutcome {
        // The claim and the move to `Downloading` are one step, so of
        // several requests at once only the first gets the offer.
        let claimed = Cell::new(false);
        let mut claim = RunGuard::new(&claimed, || self.abandon_install());
        let offer = self.step(|inner| match inner.claim_install(version) {
            Some((offer, effects)) => {
                claimed.set(true);
                (Some(offer), effects)
            }
            None => (None, Effects::default()),
        });
        let Some(offer) = offer else {
            return InstallOutcome::NothingToInstall;
        };
        let version = offer.version.to_string();

        let reported = AtomicU64::new(0);
        let installing_shown = AtomicBool::new(false);
        let on_progress = |progress: Progress| match progress {
            Progress::Downloading { downloaded, total } => {
                let last = reported.load(Ordering::Relaxed);
                if downloaded.saturating_sub(last) >= progress_step(total) {
                    reported.store(downloaded, Ordering::Relaxed);
                    self.set_phase(Phase::Downloading {
                        version: version.clone(),
                        downloaded,
                        total,
                    });
                }
            }
            // Verifying and the swap both come after the download and
            // show the same "installing" state.
            Progress::Verifying | Progress::Installing => {
                if !installing_shown.swap(true, Ordering::Relaxed) {
                    self.set_phase(Phase::Installing {
                        version: version.clone(),
                    });
                }
            }
        };

        let result = self
            .config
            .backend
            .install(&offer, &on_progress)
            .and_then(|()| {
                // The marker goes down before the relaunch is arranged,
                // so the new process finds it however quickly it starts.
                if let Err(e) = marker::write(&self.config.data_dir) {
                    log::warn!("failed to write the show-launcher marker: {e:#}");
                }
                self.config.backend.relaunch()
            });

        // The install ended with an answer; what follows is its outcome.
        claim.close();
        match result {
            Ok(()) => InstallOutcome::Installed,
            Err(e) => {
                log::error!("installing the update failed: {}", e.detail());
                let step = e.step();
                let failed = Phase::Failed {
                    step,
                    error: SharedError::new(e),
                };
                self.step(|inner| {
                    inner.install_failed(step);
                    (
                        (),
                        Effects {
                            phase: Some(failed),
                            ..Effects::default()
                        },
                    )
                });
                InstallOutcome::Failed
            }
        }
    }

    /// Never offer `version` again in automatic checks. Returns the
    /// machine to idle; closing the window is the caller's part. Does
    /// nothing unless that version is the offer that waits.
    pub fn skip(&self, version: &str) {
        let skipped = self.step(|inner| match inner.skip(version) {
            Some(version) => (
                Some(version),
                Effects {
                    phase: Some(Phase::Idle),
                    ..Effects::default()
                },
            ),
            None => (None, Effects::default()),
        });
        if let Some(version) = skipped {
            self.store(SKIPPED_VERSION_KEY, version.into());
        }
    }

    /// The update window was closed, by any of its controls.
    pub fn window_closed(&self) {
        self.step(|inner| {
            let effects = Effects {
                phase: settles_on_close(&inner.phase).then_some(Phase::Idle),
                ..Effects::default()
            };
            ((), effects)
        });
    }

    // ---- scheduling ----

    /// Run an automatic check when the user agreed to them and one is
    /// due.
    pub fn check_if_due(&self, interval: Duration) {
        if !automatic_checks_enabled(self.config.settings.get(AUTOMATIC_CHECKS_KEY).as_ref()) {
            return;
        }
        let last_check = self
            .config
            .settings
            .get(LAST_CHECK_KEY)
            .and_then(|v| v.as_i64());
        let last_failure = self.lock().last_failure;
        if schedule::check_is_due((self.config.now)(), last_check, last_failure, interval) {
            self.run_check(Trigger::Automatic);
        }
    }

    // ---- settings ----

    fn skipped_version(&self) -> Option<String> {
        self.config
            .settings
            .get(SKIPPED_VERSION_KEY)
            .and_then(|v| v.as_str().map(str::to_string))
    }

    fn store(&self, key: &str, value: Value) {
        self.config.settings.set(key, value);
        if let Err(e) = self.config.settings.save() {
            log::warn!("failed to save {key}: {}", crate::error::Chain(&e));
        }
        // The settings mirror of the app only hears of a change through
        // the store's announcement.
        self.config.settings.notify(key);
    }
}

thread_local! {
    /// The machine whose event callback runs on this thread, as an
    /// address; zero when none does.
    static ANNOUNCING_FOR: Cell<usize> = const { Cell::new(0) };
}

/// Marks the thread as running the event callbacks of one machine, so a
/// callback that calls back into a method that changes the machine fails
/// with a message instead of waiting for a lock its own thread holds.
struct InCallback;

impl InCallback {
    fn enter(machine: usize) -> Self {
        ANNOUNCING_FOR.set(machine);
        Self
    }
}

impl Drop for InCallback {
    fn drop(&mut self) {
        ANNOUNCING_FOR.set(0);
    }
}

/// A check or an install a thread took over (`claimed`) and has not
/// closed. Dropped open, which only a panic does, it runs `abandon`, so
/// the machine does not stay in `Checking` or `Downloading` for good.
struct RunGuard<'a, F: FnOnce()> {
    claimed: &'a Cell<bool>,
    abandon: Option<F>,
}

impl<'a, F: FnOnce()> RunGuard<'a, F> {
    fn new(claimed: &'a Cell<bool>, abandon: F) -> Self {
        Self {
            claimed,
            abandon: Some(abandon),
        }
    }

    /// The caller ends the run itself from here on.
    fn close(&mut self) {
        self.abandon = None;
    }
}

impl<F: FnOnce()> Drop for RunGuard<'_, F> {
    fn drop(&mut self) {
        if let Some(abandon) = self.abandon.take()
            && self.claimed.get()
        {
            abandon();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::mpsc;

    use serde_json::json;

    use super::super::backend::{CheckError, InstallError};
    use super::super::download::DownloadError;
    use super::super::{failure_detail, failure_sentence};
    use super::*;
    use crate::settings::store::FileSettingsStore;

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
            Arc::new(()),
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
    fn setting_keys_match_the_tauri_build() {
        assert_eq!(AUTOMATIC_CHECKS_KEY, "updates.automaticChecks");
        assert_eq!(LAST_CHECK_KEY, "updates.lastCheck");
        assert_eq!(SKIPPED_VERSION_KEY, "updates.skippedVersion");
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
    fn tray_names_a_postponed_update() {
        assert_eq!(tray_text(&available("0.12.0", None)), "Update to 0.12.0...");
        assert_eq!(tray_text(&Phase::Idle), TRAY_CHECK_TEXT);
        assert_eq!(tray_text(&downloading()), TRAY_CHECK_TEXT);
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

    const NOW: i64 = 1_790_000_000;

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
        inner.last_failure = Some(NOW - 10);
        let effects = inner.finish_check(found("0.12.0"), None, NOW);
        assert_eq!(effects.phase, Some(available("0.12.0", None)));
        assert!(effects.record_last_check);
        assert!(effects.show_window);
        assert_eq!(inner.update.map(|o| o.version), Some(v("0.12.0")));
        assert_eq!(inner.last_failure, None);
        assert_eq!(inner.check, None);
    }

    #[test]
    fn automatic_check_keeps_a_skipped_update_to_itself() {
        let mut inner = Inner::new();
        inner.begin_check(Trigger::Automatic);
        let effects = inner.finish_check(found("0.12.0"), Some("0.12.0"), NOW);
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
        let effects = inner.finish_check(found("0.12.0"), Some("0.12.0"), NOW);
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
            NOW,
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
            NOW,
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
            NOW,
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
            NOW,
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
        let effects = inner.finish_check(CheckEnd::Failed(error.clone()), None, NOW);
        assert_eq!(
            effects,
            Effects {
                phase: Some(Phase::Failed {
                    step: FailedStep::Check,
                    error,
                }),
                record_last_check: false,
                show_window: false
            }
        );
        assert_eq!(inner.last_failure, Some(NOW));
        assert_eq!(inner.check, None);
    }

    #[test]
    fn automatic_failure_is_only_remembered() {
        let mut inner = Inner::new();
        inner.begin_check(Trigger::Automatic);
        let effects = inner.finish_check(
            CheckEnd::Failed(SharedError::from(anyhow::anyhow!("offline: dns"))),
            None,
            NOW,
        );
        assert_eq!(effects, Effects::default());
        assert_eq!(inner.last_failure, Some(NOW));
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

        let effects = inner.finish_check(found("0.12.0"), None, NOW);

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
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        let events = Arc::new(Mutex::new(Vec::new()));
        let clock = Arc::new(Mutex::new(NOW));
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
        config.now = Box::new(move || *time.lock().unwrap());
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
            self.script_check(Ok(CheckOutcome::Available(offer(
                version,
                json!({ "releases": [{ "version": version, "notes": "n" }] }),
                None,
            ))));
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
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW)));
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
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW)));
    }

    #[test]
    fn an_automatic_check_skips_the_skipped_version_but_a_manual_one_does_not() {
        let rig = rig();
        rig.settings.set(SKIPPED_VERSION_KEY, json!("0.12.0"));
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
        let Phase::Failed { step, error } = rig.machine.phase() else {
            panic!("expected a failure");
        };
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
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), None);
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
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW)));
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
    /// postponed with "Later", as the Tauri build did.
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
        let rig = check_ends_during_an_install(Ok(CheckOutcome::Available(offer(
            "0.13.0",
            Value::Null,
            None,
        ))));
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW + 100)));
    }

    #[test]
    fn a_check_without_news_during_an_install_changes_nothing_visible() {
        let rig = check_ends_during_an_install(Ok(CheckOutcome::UpToDate));
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW + 100)));
    }

    #[test]
    fn a_failed_check_during_an_install_changes_nothing_visible() {
        let rig = check_ends_during_an_install(Err(unreachable_feed()));
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW)));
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
        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), None);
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
            if key == SKIPPED_VERSION_KEY {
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

        fn save(&self) -> Result<(), crate::settings::store::SettingsStoreError> {
            self.store.save()
        }

        fn notify(&self, key: &str) {
            self.store.notify(key);
        }

        fn subscribe(
            &self,
        ) -> tokio::sync::broadcast::Receiver<crate::settings::store::SettingChange> {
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

        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), None);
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

        let Phase::Failed { step, error } = rig.machine.phase() else {
            panic!("expected a failure");
        };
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
        rig.script_install(Err(InstallError::AuthorizationCancelled));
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
        let Phase::Failed { step, error } = rig.machine.phase() else {
            panic!("expected a failure");
        };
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
        rig.script_check(Ok(CheckOutcome::Available(offer(
            "0.12.0",
            Value::Null,
            Some(LocationProblem::DiskImage),
        ))));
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
        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), Some(json!("0.12.0")));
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
            crate::settings::store::SettingChange {
                key: LAST_CHECK_KEY.to_string(),
                value: json!(NOW),
            }
        );

        rig.machine.skip("0.12.0");
        assert_eq!(
            announced.try_recv().expect("skippedVersion announced"),
            crate::settings::store::SettingChange {
                key: SKIPPED_VERSION_KEY.to_string(),
                value: json!("0.12.0"),
            }
        );
    }

    #[test]
    fn skip_without_an_offer_stores_nothing() {
        let rig = rig();
        rig.machine.skip("0.12.0");
        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), None);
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
        rig.settings.set(AUTOMATIC_CHECKS_KEY, json!(false));
        rig.machine.check_if_due(schedule::CHECK_INTERVAL);
        assert_eq!(rig.checks_made(), 0);
    }

    #[test]
    fn the_scheduler_checks_when_due_and_waits_out_the_interval_after() {
        let rig = rig();
        rig.settings.set(AUTOMATIC_CHECKS_KEY, json!(true));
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
        rig.settings.set(AUTOMATIC_CHECKS_KEY, json!(true));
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
        rig.settings.set(AUTOMATIC_CHECKS_KEY, json!(true));
        rig.settings.set(LAST_CHECK_KEY, json!(NOW - 3600));
        rig.machine.check_if_due(schedule::CHECK_INTERVAL);
        assert_eq!(rig.checks_made(), 0);
    }
}
