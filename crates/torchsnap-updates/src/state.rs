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
// - Automatic: the scheduler, when `updates.automatic_checks` is on.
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
use torchsnap_base::error::SharedError;

use super::backend::{
    CheckContext, CheckOutcome, InstallError, Offer, Progress, UpdateBackend, update_thread,
};
use super::location::LocationProblem;
use super::release_notes::{self, ReleaseNotes};
use super::{marker, schedule};
use torchsnap_base::settings::keys::{
    SettingKey as _, UpdatesAutomaticChecks, UpdatesLastCheck, UpdatesSkippedVersion,
};
use torchsnap_base::settings::store::SettingsStore;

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
        /// Where the window's download goes after a step that "Try Again"
        /// installs again: the release file of that offer. `None` for a
        /// failed check and a failed restart, which offer no download.
        download_url: Option<String>,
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
    /// The phase changed to this one.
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
    last_failure_unix_seconds: Option<i64>,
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
            last_failure_unix_seconds: None,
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
    fn finish_check(
        &mut self,
        end: CheckEnd,
        stored_skip: Option<&str>,
        now_unix_seconds: i64,
    ) -> Effects {
        let skipped = self.skipped.as_deref().or(stored_skip);
        let trigger = self.check.take().expect("a check ends only after it began");
        let manual = trigger == Trigger::Manual;
        // An install owns the phase and the offer from its claim on. The
        // check still tells when the feed was last reached or not.
        if installing(&self.phase) {
            return match end {
                CheckEnd::Failed(_) => {
                    self.last_failure_unix_seconds = Some(now_unix_seconds);
                    Effects::default()
                }
                _ => {
                    self.last_failure_unix_seconds = None;
                    Effects {
                        record_last_check: true,
                        ..Effects::default()
                    }
                }
            };
        }
        match end {
            CheckEnd::Found { offer, available } => {
                self.last_failure_unix_seconds = None;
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
                self.last_failure_unix_seconds = None;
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
                self.last_failure_unix_seconds = None;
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
                self.last_failure_unix_seconds = Some(now_unix_seconds);
                Effects {
                    phase: manual.then_some(Phase::Failed {
                        step: FailedStep::Check,
                        error,
                        download_url: None,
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
        download_url: offer.download_url.clone(),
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
    pub now_unix_seconds: Box<dyn Fn() -> i64 + Send + Sync>,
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
            now_unix_seconds: Box::new(torchsnap_base::time::now_unix_seconds),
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
        let began_at_unix_seconds = (self.config.now_unix_seconds)();
        let mut open_run = RunGuard::new(&started, || self.abandon_check(began_at_unix_seconds));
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
            Ok(CheckOutcome::Available(offer)) => {
                log::info!(
                    thread = update_thread(&offer.version).as_str(), version:% = offer.version;
                    "Checked for updates: found version {}", offer.version
                );
                CheckEnd::Found {
                    available: Box::new(available_from_offer(
                        &self.config.context.installed,
                        &offer,
                        (self.config.pending_gadget_changes)(),
                    )),
                    offer,
                }
            }
            Ok(CheckOutcome::UpToDate) => {
                let installed = self.config.context.installed.to_string();
                log::info!(
                    version = installed.as_str();
                    "Checked for updates: {installed} is the newest"
                );
                CheckEnd::NothingNew { installed }
            }
            Ok(CheckOutcome::Unsupported { version, needs }) => CheckEnd::Unsupported {
                version: version.to_string(),
                needs_macos: format_macos(needs),
            },
            Err(e) => {
                // The chain, not `detail()`: a record is one line.
                let reason = torchsnap_base::error::Chain(&e).to_string();
                log::error!(reason = reason.as_str(); "Could not check for updates: {reason}");
                CheckEnd::Failed(SharedError::new(e))
            }
        };
        let skipped = self.skipped_version();
        let now_unix_seconds = (self.config.now_unix_seconds)();
        // From here the run ends below. A panic out of this step must not
        // make the guard end it a second time while the stack unwinds.
        open_run.close();
        self.end_check(end, skipped.as_deref(), now_unix_seconds);
    }

    /// End the check that stopped without an answer.
    fn abandon_check(&self, now_unix_seconds: i64) {
        log::error!("Could not finish the update check: it stopped unexpectedly");
        let error = SharedError::from(anyhow::anyhow!("the update check stopped unexpectedly"));
        self.end_check(CheckEnd::Failed(error), None, now_unix_seconds);
    }

    /// End the install that stopped without an answer, in a failure the
    /// window can retry for the same offer.
    fn abandon_install(&self) {
        // The claim moved the phase to `Downloading` or `Installing`, which
        // name the version. A run that stopped before the claim finished
        // has none.
        let version = match self.phase() {
            Phase::Downloading { version, .. } | Phase::Installing { version } => Some(version),
            _ => None,
        };
        match version {
            Some(version) => log::error!(
                thread = update_thread(&version).as_str(), version:% = version;
                "Could not finish installing the update: it stopped unexpectedly"
            ),
            None => log::error!("Could not finish installing the update: it stopped unexpectedly"),
        }
        let error = SharedError::from(anyhow::anyhow!("the update install stopped unexpectedly"));
        self.step(|inner| {
            let failed = Phase::Failed {
                step: FailedStep::Download,
                error,
                download_url: inner
                    .update
                    .as_ref()
                    .map(|offer| offer.download_url.clone()),
            };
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
    fn end_check(&self, end: CheckEnd, skipped: Option<&str>, now_unix_seconds: i64) {
        let record = self.step(|inner| {
            let effects = inner.finish_check(end, skipped, now_unix_seconds);
            (effects.record_last_check, effects)
        });
        if record {
            self.store(UpdatesLastCheck::KEY, now_unix_seconds.into(), None);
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
        let thread = update_thread(&version);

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
                    log::warn!(
                        thread = thread.as_str(), reason:% = format_args!("{e:#}");
                        "Could not write the show-launcher marker: {e:#}"
                    );
                }
                self.config.backend.relaunch()
            });

        // The install ended with an answer; what follows is its outcome.
        claim.close();
        match result {
            Ok(()) => {
                log::info!(
                    thread = thread.as_str(), version:% = version;
                    "Installed the update; restarting to finish it, version {version}"
                );
                InstallOutcome::Installed
            }
            Err(e) => {
                // A place the app cannot be replaced in has no cause of its
                // own, and its sentence says why.
                let reason = match &e {
                    InstallError::Location(problem) => problem.message().to_owned(),
                    _ => torchsnap_base::error::Chain(&e).to_string(),
                };
                log::error!(
                    thread = thread.as_str(), version:% = version, reason = reason.as_str();
                    "Could not install the update to {version}: {reason}"
                );
                let step = e.step();
                let failed = Phase::Failed {
                    step,
                    error: SharedError::new(e),
                    download_url: step.retries_install().then(|| offer.download_url.clone()),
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
            let thread = update_thread(&version);
            self.store(UpdatesSkippedVersion::KEY, version.into(), Some(&thread));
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
        if !automatic_checks_enabled(
            self.config
                .settings
                .get(UpdatesAutomaticChecks::KEY)
                .as_ref(),
        ) {
            return;
        }
        let last_check_unix_seconds = self
            .config
            .settings
            .get(UpdatesLastCheck::KEY)
            .and_then(|v| v.as_i64());
        let last_failure_unix_seconds = self.lock().last_failure_unix_seconds;
        if schedule::check_is_due(
            (self.config.now_unix_seconds)(),
            last_check_unix_seconds,
            last_failure_unix_seconds,
            interval,
        ) {
            self.run_check(Trigger::Automatic);
        }
    }

    // ---- settings ----

    fn skipped_version(&self) -> Option<String> {
        self.config
            .settings
            .get(UpdatesSkippedVersion::KEY)
            .and_then(|v| v.as_str().map(str::to_string))
    }

    /// Write one setting. `thread` is the update the write belongs to, for
    /// the warning of a failed save.
    fn store(&self, key: &str, value: Value, thread: Option<&str>) {
        self.config.settings.set(key, value);
        if let Err(e) = self.config.settings.save() {
            let cause = torchsnap_base::error::Chain(&e);
            match thread {
                Some(thread) => log::warn!(
                    thread = thread, key = key, reason:% = cause;
                    "Could not save {key}: {cause}"
                ),
                None => log::warn!(key = key, reason:% = cause; "Could not save {key}: {cause}"),
            }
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
#[path = "state_tests.rs"]
mod tests;
