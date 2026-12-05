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
// The machine asks an `UpdateBackend` for checks and installs and never
// touches the network or the bundle itself. Every method that calls the
// backend blocks, so callers run it off the main thread. What the app
// has to do on a change (show a phase, open the window) reaches it as
// `UpdateEvent`s from the `events` callback.
//
// The decisions are small pure functions next to the code that uses
// them, so the tests cover them without a backend.
// =========================================================

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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
    check_running: bool,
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

/// What the machine does after a transition, in this order: set the
/// phase, remember the successful check, show the update window.
#[derive(Debug, Default, PartialEq)]
struct Effects {
    phase: Option<Phase>,
    record_last_check: bool,
    show_window: bool,
}

impl Inner {
    fn new() -> Self {
        Self {
            phase: Phase::Idle,
            update: None,
            last_failure: None,
            check_running: false,
        }
    }

    /// Start a check, or `None` when one runs or an update installs.
    fn begin_check(&mut self, trigger: Trigger) -> Option<Effects> {
        if is_busy(self.check_running, &self.phase) {
            return None;
        }
        self.check_running = true;
        Some(match trigger {
            Trigger::Manual => Effects {
                phase: Some(Phase::Checking),
                show_window: true,
                ..Effects::default()
            },
            Trigger::Automatic => Effects::default(),
        })
    }

    fn finish_check(
        &mut self,
        trigger: Trigger,
        end: CheckEnd,
        skipped: Option<&str>,
        now: i64,
    ) -> Effects {
        self.check_running = false;
        let manual = trigger == Trigger::Manual;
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

    /// An update postponed with "Later" waits in the tray.
    fn has_postponed_update(&self) -> bool {
        matches!(self.phase, Phase::Available(_))
    }

    /// The update to install, if the phase allows installing, or a failed
    /// install step left the offer for a retry.
    fn install_target(&self) -> Option<Offer> {
        if installable(&self.phase) || retryable(&self.phase) {
            self.update.clone()
        } else {
            None
        }
    }

    /// Forget the offered update; returns its version for the skip list.
    fn skip(&mut self) -> Option<String> {
        self.update = None;
        skip_target(&self.phase)
    }

    /// A failed install keeps the offer when "Try Again" can run the
    /// install again; otherwise the next check fetches a new one.
    fn install_failed(&mut self, step: FailedStep) {
        if !step.retries_install() {
            self.update = None;
        }
    }
}

/// A second check while one runs, or while an update installs, would
/// only race the first.
fn is_busy(check_running: bool, phase: &Phase) -> bool {
    check_running || matches!(phase, Phase::Downloading { .. } | Phase::Installing { .. })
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
/// so does one that is installing.
fn settles_on_close(phase: &Phase) -> bool {
    !matches!(
        phase,
        Phase::Available(_) | Phase::Downloading { .. } | Phase::Installing { .. }
    )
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
    /// Called outside the machine's lock, so it may read the machine.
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
    config: UpdateConfig,
}

impl UpdateMachine {
    pub fn new(config: UpdateConfig) -> Self {
        Self {
            inner: Mutex::new(Inner::new()),
            config,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .expect("update state lock is never poisoned")
    }

    /// The phase for a window that opens or reloads.
    pub fn phase(&self) -> Phase {
        self.lock().phase.clone()
    }

    /// Whether the tray should show the postponed update instead of
    /// starting a check.
    pub fn has_postponed_update(&self) -> bool {
        self.lock().has_postponed_update()
    }

    fn emit(&self, event: UpdateEvent) {
        (self.config.events)(event);
    }

    fn set_phase(&self, phase: Phase) {
        self.lock().phase = phase.clone();
        self.emit(UpdateEvent::PhaseChanged(phase));
    }

    /// Carry out the phase change and the window part of [`Effects`].
    fn apply(&self, effects: Effects) {
        if let Some(phase) = effects.phase {
            self.set_phase(phase);
        }
        if effects.show_window {
            self.emit(UpdateEvent::ShowWindow);
        }
    }

    // ---- checking ----

    /// Run one check against the backend and apply its outcome.
    pub fn run_check(&self, trigger: Trigger) {
        let begun = self.lock().begin_check(trigger);
        let Some(effects) = begun else {
            if trigger == Trigger::Manual {
                self.emit(UpdateEvent::ShowWindow);
            }
            return;
        };
        self.apply(effects);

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
        let effects = self
            .lock()
            .finish_check(trigger, end, skipped.as_deref(), now);
        if effects.record_last_check {
            self.store(LAST_CHECK_KEY, now.into());
        }
        self.apply(effects);
    }

    // ---- window actions ----

    /// Download and install the offered update, or run the install again
    /// for the same offer after a failed install step. The caller quits
    /// the app on [`InstallOutcome::Installed`].
    pub fn install(&self) -> InstallOutcome {
        let Some(offer) = self.lock().install_target() else {
            return InstallOutcome::NothingToInstall;
        };
        let version = offer.version.to_string();
        self.set_phase(Phase::Downloading {
            version: version.clone(),
            downloaded: 0,
            total: None,
        });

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

        match result {
            Ok(()) => InstallOutcome::Installed,
            Err(e) => {
                log::error!("installing the update failed: {}", e.detail());
                self.lock().install_failed(e.step());
                self.set_phase(Phase::Failed {
                    step: e.step(),
                    error: SharedError::new(e),
                });
                InstallOutcome::Failed
            }
        }
    }

    /// Never offer this version again in automatic checks. Returns the
    /// machine to idle; closing the window is the caller's part.
    pub fn skip(&self) {
        let version = self.lock().skip();
        if let Some(version) = version {
            self.store(SKIPPED_VERSION_KEY, version.into());
        }
        self.set_phase(Phase::Idle);
    }

    /// The update window was closed, by any of its controls.
    pub fn window_closed(&self) {
        let settles = settles_on_close(&self.lock().phase);
        if settles {
            self.set_phase(Phase::Idle);
        }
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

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
    fn busy_while_checking_downloading_or_installing() {
        assert!(is_busy(true, &Phase::Idle));
        assert!(is_busy(false, &downloading()));
        assert!(is_busy(false, &installing()));
        assert!(!is_busy(false, &Phase::Idle));
        assert!(!is_busy(false, &available("0.12.0", None)));
        assert!(!is_busy(false, &failed(FailedStep::Check, "x")));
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
        assert!(settles_on_close(&Phase::Checking));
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
        let effects = inner
            .begin_check(Trigger::Manual)
            .expect("idle state starts a check");
        assert_eq!(
            effects,
            Effects {
                phase: Some(Phase::Checking),
                record_last_check: false,
                show_window: true
            }
        );
        assert!(inner.check_running);
    }

    #[test]
    fn automatic_check_starts_silently() {
        let mut inner = Inner::new();
        assert_eq!(
            inner.begin_check(Trigger::Automatic),
            Some(Effects::default())
        );
    }

    #[test]
    fn no_second_check_while_one_runs() {
        let mut inner = Inner::new();
        inner
            .begin_check(Trigger::Automatic)
            .expect("first check starts");
        assert_eq!(inner.begin_check(Trigger::Manual), None);
    }

    #[test]
    fn no_check_while_an_update_installs() {
        let mut inner = Inner::new();
        inner.phase = downloading();
        assert_eq!(inner.begin_check(Trigger::Manual), None);
        inner.phase = installing();
        assert_eq!(inner.begin_check(Trigger::Automatic), None);
    }

    #[test]
    fn found_update_is_offered_and_kept() {
        let mut inner = Inner::new();
        inner.begin_check(Trigger::Automatic);
        inner.last_failure = Some(NOW - 10);
        let effects = inner.finish_check(Trigger::Automatic, found("0.12.0"), None, NOW);
        assert_eq!(effects.phase, Some(available("0.12.0", None)));
        assert!(effects.record_last_check);
        assert!(effects.show_window);
        assert_eq!(inner.update.map(|o| o.version), Some(v("0.12.0")));
        assert_eq!(inner.last_failure, None);
        assert!(!inner.check_running);
    }

    #[test]
    fn automatic_check_keeps_a_skipped_update_to_itself() {
        let mut inner = Inner::new();
        inner.begin_check(Trigger::Automatic);
        let effects = inner.finish_check(Trigger::Automatic, found("0.12.0"), Some("0.12.0"), NOW);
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
        let effects = inner.finish_check(Trigger::Manual, found("0.12.0"), Some("0.12.0"), NOW);
        assert_eq!(effects.phase, Some(available("0.12.0", None)));
        assert!(inner.update.is_some());
    }

    #[test]
    fn manual_check_reports_up_to_date() {
        let mut inner = Inner::new();
        inner.begin_check(Trigger::Manual);
        let effects = inner.finish_check(
            Trigger::Manual,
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
            Trigger::Automatic,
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
            Trigger::Manual,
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
            Trigger::Automatic,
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
        let effects =
            inner.finish_check(Trigger::Manual, CheckEnd::Failed(error.clone()), None, NOW);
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
        assert!(!inner.check_running);
    }

    #[test]
    fn automatic_failure_is_only_remembered() {
        let mut inner = Inner::new();
        inner.begin_check(Trigger::Automatic);
        let effects = inner.finish_check(
            Trigger::Automatic,
            CheckEnd::Failed(SharedError::from(anyhow::anyhow!("offline: dns"))),
            None,
            NOW,
        );
        assert_eq!(effects, Effects::default());
        assert_eq!(inner.last_failure, Some(NOW));
    }

    #[test]
    fn an_offered_update_is_postponed_until_installed_or_skipped() {
        let mut inner = Inner::new();
        assert!(!inner.has_postponed_update());
        inner.phase = available("0.12.0", None);
        assert!(inner.has_postponed_update());
    }

    #[test]
    fn install_target_needs_an_installable_phase() {
        let mut inner = Inner::new();
        inner.update = Some(offer("0.12.0", Value::Null, None));
        assert!(inner.install_target().is_none());
        inner.phase = available("0.12.0", None);
        assert!(inner.install_target().is_some());
        inner.phase = available("0.12.0", Some(LocationProblem::DiskImage));
        assert!(inner.install_target().is_none());
    }

    #[test]
    fn skip_forgets_the_update_and_names_its_version() {
        let mut inner = Inner::new();
        inner.phase = available("0.12.0", None);
        inner.update = Some(offer("0.12.0", Value::Null, None));
        assert_eq!(inner.skip().as_deref(), Some("0.12.0"));
        assert!(inner.update.is_none());
    }

    #[test]
    fn a_failed_install_step_keeps_the_offer_for_a_retry() {
        let mut inner = Inner::new();
        inner.update = Some(offer("0.12.0", Value::Null, None));
        inner.phase = failed(FailedStep::Download, "x");
        assert!(inner.install_target().is_some());
    }

    #[test]
    fn a_failed_install_step_with_a_dropped_offer_has_nothing_to_retry() {
        let mut inner = Inner::new();
        inner.update = Some(offer("0.12.0", Value::Null, None));
        inner.install_failed(FailedStep::Relaunch);
        inner.phase = failed(FailedStep::Relaunch, "x");
        assert!(inner.update.is_none());
        assert!(inner.install_target().is_none());
    }

    #[test]
    fn a_failed_check_never_installs_a_stale_offer() {
        let mut inner = Inner::new();
        inner.update = Some(offer("0.12.0", Value::Null, None));
        inner.phase = failed(FailedStep::Check, "x");
        assert!(inner.install_target().is_none());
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
    }

    impl UpdateBackend for FakeBackend {
        fn check(&self, context: &CheckContext) -> Result<CheckOutcome, CheckError> {
            self.check_contexts.lock().unwrap().push(context.clone());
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
        machine: UpdateMachine,
        backend: Arc<FakeBackend>,
        settings: Arc<FileSettingsStore>,
        events: Arc<Mutex<Vec<UpdateEvent>>>,
        clock: Arc<Mutex<i64>>,
        dir: tempfile::TempDir,
    }

    fn rig() -> Rig {
        let dir = tempfile::tempdir().expect("temp dir");
        let backend = Arc::new(FakeBackend::default());
        let settings = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        let events = Arc::new(Mutex::new(Vec::new()));
        let clock = Arc::new(Mutex::new(NOW));
        let mut config = UpdateConfig::new(
            backend.clone(),
            settings.clone(),
            dir.path().join("data"),
            CheckContext {
                installed: v("0.11.1"),
                os_version: (15, 1, 0),
            },
        );
        let sink = events.clone();
        config.events = Box::new(move |event| sink.lock().unwrap().push(event));
        let time = clock.clone();
        config.now = Box::new(move || *time.lock().unwrap());
        config.pending_gadget_changes = Box::new(|| 2);
        Rig {
            machine: UpdateMachine::new(config),
            backend,
            settings,
            events,
            clock,
            dir,
        }
    }

    impl Rig {
        fn script_check(&self, outcome: Result<CheckOutcome, CheckError>) {
            self.backend.checks.lock().unwrap().push_back(outcome);
        }

        fn script_install(&self, result: Result<(), InstallError>) {
            self.backend.installs.lock().unwrap().push_back(result);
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
        assert!(rig.machine.has_postponed_update());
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
        assert_eq!(rig.machine.install(), InstallOutcome::NothingToInstall);
        assert_eq!(rig.settings.get(LAST_CHECK_KEY), Some(json!(NOW)));
    }

    #[test]
    fn a_manual_check_during_a_running_one_only_shows_the_window() {
        let rig = rig();
        rig.machine.lock().check_running = true;
        rig.machine.run_check(Trigger::Manual);
        assert_eq!(rig.events(), [UpdateEvent::ShowWindow]);
        assert_eq!(rig.checks_made(), 0);
    }

    #[test]
    fn an_automatic_check_during_a_running_one_does_nothing() {
        let rig = rig();
        rig.machine.lock().check_running = true;
        rig.machine.run_check(Trigger::Automatic);
        assert!(rig.events().is_empty());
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

        assert_eq!(rig.machine.install(), InstallOutcome::Installed);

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
        rig.machine.install();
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

        assert_eq!(rig.machine.install(), InstallOutcome::Failed);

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

        assert_eq!(rig.machine.install(), InstallOutcome::Failed);
        assert!(matches!(
            rig.machine.phase(),
            Phase::Failed {
                step: FailedStep::Download,
                ..
            }
        ));
        assert_eq!(rig.machine.install(), InstallOutcome::Installed);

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
        assert_eq!(rig.machine.install(), InstallOutcome::Failed);
        assert_eq!(rig.machine.install(), InstallOutcome::Installed);
    }

    #[test]
    fn a_failed_check_leaves_nothing_to_install() {
        let rig = rig();
        rig.offered("0.12.0");
        rig.machine.run_check(Trigger::Manual);
        rig.script_check(Err(unreachable_feed()));
        rig.machine.run_check(Trigger::Manual);
        assert!(matches!(rig.machine.phase(), Phase::Failed { .. }));
        assert_eq!(rig.machine.install(), InstallOutcome::NothingToInstall);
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

        assert_eq!(rig.machine.install(), InstallOutcome::Failed);
        let Phase::Failed { step, error } = rig.machine.phase() else {
            panic!("expected a failure");
        };
        assert_eq!(step, FailedStep::Relaunch);
        let sentence = failure_sentence(&error);
        assert!(sentence.contains("could not restart"), "{sentence}");
        assert!(failure_detail(&error).contains("no open"));
        assert_eq!(
            rig.machine.install(),
            InstallOutcome::NothingToInstall,
            "the new bundle is in place, so there is nothing to retry"
        );
    }

    #[test]
    fn nothing_installs_without_an_offer() {
        let rig = rig();
        assert_eq!(rig.machine.install(), InstallOutcome::NothingToInstall);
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
        assert_eq!(rig.machine.install(), InstallOutcome::NothingToInstall);
        assert!(rig.backend.installed_versions.lock().unwrap().is_empty());
    }

    #[test]
    fn skip_stores_the_version_and_returns_to_idle() {
        let rig = rig();
        rig.offered("0.12.0");
        rig.machine.run_check(Trigger::Manual);
        rig.machine.skip();
        assert_eq!(rig.machine.phase(), Phase::Idle);
        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), Some(json!("0.12.0")));
        assert_eq!(rig.machine.install(), InstallOutcome::NothingToInstall);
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

        rig.machine.skip();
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
        rig.machine.skip();
        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), None);
    }

    #[test]
    fn closing_the_window_keeps_an_offer_and_settles_a_result() {
        let rig = rig();
        rig.offered("0.12.0");
        rig.machine.run_check(Trigger::Manual);
        rig.machine.window_closed();
        assert!(matches!(rig.machine.phase(), Phase::Available(_)));

        rig.machine.skip();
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
