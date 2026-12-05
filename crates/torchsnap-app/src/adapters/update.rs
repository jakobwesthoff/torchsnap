// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `UpdatePort` over core's update state machine and the feed backend.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use torchsnap_core::error::Chain;

use futures::stream::BoxStream;
use futures::{Stream, StreamExt as _};
use semver::Version;
use tokio::sync::broadcast;
use torchsnap_core::settings::store::SettingsStore;
use torchsnap_core::updates::backend::{
    CheckContext, CheckError, CheckOutcome, InstallError, Offer, Progress, UpdateBackend,
};
use torchsnap_core::updates::engine::{FeedBackend, SetupError};
use torchsnap_core::updates::state::{
    InstallOutcome, Phase, Trigger, UpdateConfig, UpdateEvent, UpdateMachine,
};
use torchsnap_platform::Platform;

use super::bundle_swap::PlatformBundleSwap;
use crate::bridge::pump::{self, Broadcast};
use crate::ports::update::UpdatePort;

/// Events the machine sends while no model listens. A model that falls
/// further behind than this reads the phase again.
const EVENT_CAPACITY: usize = 64;

pub struct CoreUpdate {
    machine: Arc<UpdateMachine>,
    events: broadcast::Sender<UpdateEvent>,
}

/// What [`CoreUpdate::new`] needs besides the backend.
pub struct UpdateParts {
    pub settings: Arc<dyn SettingsStore>,
    /// Where the "show launcher after the update" marker goes.
    pub data_dir: PathBuf,
    pub context: CheckContext,
    /// Gadget installs and uninstalls the restart will also apply.
    pub pending_gadget_changes: Box<dyn Fn() -> usize + Send + Sync>,
}

impl CoreUpdate {
    pub fn new(backend: Arc<dyn UpdateBackend>, parts: UpdateParts) -> Self {
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let sender = events.clone();
        let mut config = UpdateConfig::new(backend, parts.settings, parts.data_dir, parts.context);
        config.pending_gadget_changes = parts.pending_gadget_changes;
        // A send fails only while nobody listens, which loses nothing: a
        // model reads the phase when it subscribes.
        config.events = Box::new(move |event| {
            torchsnap_core::best_effort::discard(sender.send(event), "the receiver may be gone");
        });
        Self {
            machine: Arc::new(UpdateMachine::new(config)),
            events,
        }
    }
}

// =========================================================
// The production backend
// =========================================================

/// The feed backend over the platform's bundle installer. Fails when the
/// feed override names a URL the build does not accept.
pub fn feed_backend(platform: &Platform) -> Result<Arc<dyn UpdateBackend>, SetupError> {
    let swap = Arc::new(PlatformBundleSwap::new(platform.bundle.clone()));
    Ok(Arc::new(FeedBackend::from_environment(swap)?))
}

/// What a check tells the feed about this copy.
pub fn check_context(platform: &Platform) -> CheckContext {
    let installed = Version::parse(env!("CARGO_PKG_VERSION"))
        .expect("Cargo only builds packages with a semver version");
    // A Mac whose version cannot be read must not be told that no
    // release fits it, so it counts as newer than any `min_macos`.
    let os_version = platform.system.os_version().unwrap_or_else(|error| {
        log::warn!(
            "the macOS version is unknown, updates are not held back: {}",
            Chain(&error)
        );
        (u32::MAX, 0, 0)
    });
    CheckContext {
        installed,
        os_version,
    }
}

/// Stands in for the feed backend when its setup failed, so the update
/// window still opens and says what is wrong instead of the app lacking
/// an update model.
pub struct UnavailableBackend {
    error: SetupError,
}

impl UnavailableBackend {
    pub fn new(error: SetupError) -> Self {
        Self { error }
    }
}

impl UpdateBackend for UnavailableBackend {
    fn check(&self, _context: &CheckContext) -> Result<CheckOutcome, CheckError> {
        Err(CheckError::InvalidFeed(Box::new(self.error.clone())))
    }

    fn install(&self, _offer: &Offer, _progress: &dyn Fn(Progress)) -> Result<(), InstallError> {
        Err(InstallError::Staging(Box::new(self.error.clone())))
    }

    fn relaunch(&self) -> Result<(), InstallError> {
        Err(InstallError::Relaunch(Box::new(self.error.clone())))
    }
}

/// A receiver that fell behind lost events, so what it gets instead is
/// the phase the machine is in now.
fn lag_to_phase(
    items: impl Stream<Item = Broadcast<UpdateEvent>> + Send + 'static,
    machine: Arc<UpdateMachine>,
) -> impl Stream<Item = UpdateEvent> + Send + 'static {
    items.map(move |item| match item {
        Broadcast::Item(event) => event,
        Broadcast::Lagged(_) => UpdateEvent::PhaseChanged(machine.phase()),
    })
}

impl UpdatePort for CoreUpdate {
    fn phase(&self) -> Phase {
        self.machine.phase()
    }

    fn changes(&self) -> BoxStream<'static, UpdateEvent> {
        lag_to_phase(
            pump::broadcast_stream(self.events.subscribe()),
            self.machine.clone(),
        )
        .boxed()
    }

    fn check(&self, trigger: Trigger) {
        self.machine.run_check(trigger);
    }

    fn install(&self, version: Option<&str>) -> InstallOutcome {
        self.machine.install(version)
    }

    fn skip(&self, version: &str) {
        self.machine.skip(version);
    }

    fn window_closed(&self) {
        self.machine.window_closed();
    }

    fn check_if_due(&self, interval: Duration) {
        self.machine.check_if_due(interval);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use torchsnap_core::error::find_source;
    use torchsnap_core::settings::store::FileSettingsStore;
    use torchsnap_core::updates::download::DownloadError;
    use torchsnap_core::updates::failure_sentence;
    use torchsnap_core::updates::marker;
    use torchsnap_core::updates::state::{Available, FailedStep, SKIPPED_VERSION_KEY};

    use super::*;
    use crate::test_support::update::{FakeBackend, offer};

    struct Rig {
        update: CoreUpdate,
        backend: Arc<FakeBackend>,
        settings: Arc<FileSettingsStore>,
        dir: tempfile::TempDir,
    }

    fn rig() -> Rig {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("empty store"),
        );
        let backend = FakeBackend::new();
        let update = CoreUpdate::new(
            backend.clone(),
            UpdateParts {
                settings: settings.clone(),
                data_dir: dir.path().to_path_buf(),
                context: CheckContext {
                    installed: Version::new(0, 16, 0),
                    os_version: (15, 4, 0),
                },
                pending_gadget_changes: Box::new(|| 2),
            },
        );
        Rig {
            update,
            backend,
            settings,
            dir,
        }
    }

    fn drain(changes: &mut BoxStream<'static, UpdateEvent>) -> Vec<UpdateEvent> {
        let mut events = Vec::new();
        while let Some(Some(event)) = changes.next().now_or_never() {
            events.push(event);
        }
        events
    }

    use futures::FutureExt as _;

    fn phases(events: &[UpdateEvent]) -> Vec<Phase> {
        events
            .iter()
            .filter_map(|event| match event {
                UpdateEvent::PhaseChanged(phase) => Some(phase.clone()),
                UpdateEvent::ShowWindow => None,
            })
            .collect()
    }

    #[test]
    fn a_manual_check_that_finds_a_release_announces_checking_then_available() {
        let rig = rig();
        rig.backend
            .push_check(Ok(CheckOutcome::Available(offer("0.17.0"))));
        let mut changes = rig.update.changes();

        rig.update.check(Trigger::Manual);

        let events = drain(&mut changes);
        let phases = phases(&events);
        assert_eq!(phases.first(), Some(&Phase::Checking));
        let Some(Phase::Available(Available {
            version,
            pending_gadget_changes,
            ..
        })) = phases.last()
        else {
            panic!("expected Available last, got {phases:?}");
        };
        assert_eq!(version, "0.17.0");
        assert_eq!(*pending_gadget_changes, 2, "the closure feeds the count");
        assert!(events.contains(&UpdateEvent::ShowWindow), "manual shows");
        assert_eq!(rig.update.phase(), phases.last().cloned().expect("a phase"));
    }

    #[test]
    fn a_check_without_a_release_ends_up_to_date() {
        let rig = rig();
        rig.update.check(Trigger::Manual);
        assert_eq!(
            rig.update.phase(),
            Phase::UpToDate {
                installed: "0.16.0".into()
            }
        );
    }

    #[test]
    fn install_reports_progress_writes_the_marker_and_relaunches() {
        let rig = rig();
        rig.backend
            .push_check(Ok(CheckOutcome::Available(offer("0.17.0"))));
        rig.backend.script_install(
            vec![
                Progress::Downloading {
                    downloaded: 600,
                    total: Some(1000),
                },
                Progress::Verifying,
                Progress::Installing,
            ],
            Ok(()),
        );
        rig.update.check(Trigger::Manual);
        let mut changes = rig.update.changes();

        let outcome = rig.update.install(Some("0.17.0"));

        assert_eq!(outcome, InstallOutcome::Installed);
        let phases = phases(&drain(&mut changes));
        assert!(
            phases.iter().any(|phase| matches!(
                phase,
                Phase::Downloading {
                    downloaded: 600,
                    ..
                }
            )),
            "{phases:?}"
        );
        assert!(
            phases
                .iter()
                .any(|phase| matches!(phase, Phase::Installing { .. })),
            "{phases:?}"
        );
        assert_eq!(rig.backend.calls(), ["check", "install 0.17.0", "relaunch"]);
        assert!(
            marker::take(rig.dir.path()),
            "the marker waits for the next start"
        );
    }

    #[test]
    fn a_failed_install_ends_in_failed_without_a_marker() {
        let rig = rig();
        rig.backend
            .push_check(Ok(CheckOutcome::Available(offer("0.17.0"))));
        rig.backend
            .script_install(vec![], Err(InstallError::AuthorizationCancelled));
        rig.update.check(Trigger::Manual);

        let outcome = rig.update.install(Some("0.17.0"));

        assert_eq!(outcome, InstallOutcome::Failed);
        assert!(
            matches!(
                rig.update.phase(),
                Phase::Failed { step: FailedStep::Install, ref error }
                    if failure_sentence(error).contains("administrator password")
            ),
            "{:?}",
            rig.update.phase()
        );
        assert!(!marker::take(rig.dir.path()));
        assert_eq!(rig.backend.calls(), ["check", "install 0.17.0"]);
    }

    #[test]
    fn a_failed_check_ends_in_failed() {
        let rig = rig();
        rig.backend
            .push_check(Err(CheckError::Unreachable(DownloadError::Transport(
                "dns".into(),
            ))));
        rig.update.check(Trigger::Manual);
        assert!(matches!(rig.update.phase(), Phase::Failed { .. }));
    }

    #[test]
    fn an_unavailable_backend_keeps_the_setup_error_as_the_cause_of_each_failure() {
        let backend = UnavailableBackend::new(SetupError::NotHttps {
            text: "http://feed.test".into(),
        });
        let context = CheckContext {
            installed: Version::new(0, 16, 0),
            os_version: (15, 4, 0),
        };
        let check = backend.check(&context).expect_err("the check fails");
        let install = backend
            .install(&offer("0.17.0"), &|_| {})
            .expect_err("the install fails");
        let relaunch = backend.relaunch().expect_err("the relaunch fails");
        for chain in [
            Chain(&check).to_string(),
            Chain(&install).to_string(),
            Chain(&relaunch).to_string(),
        ] {
            assert!(
                chain.ends_with("TORCHSNAP_UPDATE_FEED \"http://feed.test\" is not an https URL"),
                "{chain}"
            );
        }
        assert!(find_source::<SetupError>(&check).is_some());
    }

    #[test]
    fn skip_stores_the_version_and_returns_to_idle() {
        let rig = rig();
        rig.backend
            .push_check(Ok(CheckOutcome::Available(offer("0.17.0"))));
        rig.update.check(Trigger::Manual);

        rig.update.skip("0.17.0");

        assert_eq!(rig.update.phase(), Phase::Idle);
        assert_eq!(rig.settings.get(SKIPPED_VERSION_KEY), Some(json!("0.17.0")));
    }

    #[test]
    fn a_subscription_sees_an_event_sent_before_its_first_poll() {
        let rig = rig();
        let mut changes = rig.update.changes();
        rig.update.check(Trigger::Manual);
        assert!(!drain(&mut changes).is_empty());
    }

    #[test]
    fn a_lag_becomes_the_current_phase() {
        let rig = rig();
        let machine = rig.update.machine.clone();
        let stream = lag_to_phase(
            futures::stream::iter([Broadcast::Lagged(5)]),
            machine.clone(),
        );
        let mut stream = stream.boxed();
        assert_eq!(
            stream.next().now_or_never(),
            Some(Some(UpdateEvent::PhaseChanged(machine.phase())))
        );
    }

    #[test]
    fn closing_the_window_keeps_an_offer_that_waits() {
        let rig = rig();
        rig.backend
            .push_check(Ok(CheckOutcome::Available(offer("0.17.0"))));
        rig.update.check(Trigger::Manual);
        assert!(matches!(rig.update.phase(), Phase::Available(_)));
        rig.update.window_closed();
        assert!(
            matches!(rig.update.phase(), Phase::Available(_)),
            "Later keeps the offer"
        );
    }

    /// The tray item "Update to X..." and the Settings button both start
    /// a manual check; with an offer waiting the machine shows the offer.
    #[test]
    fn a_manual_check_while_an_offer_waits_shows_the_window_and_asks_the_feed_nothing() {
        let rig = rig();
        rig.backend
            .push_check(Ok(CheckOutcome::Available(offer("0.17.0"))));
        rig.update.check(Trigger::Manual);
        let mut changes = rig.update.changes();
        let waiting = rig.update.phase();

        rig.update.check(Trigger::Manual);

        assert_eq!(drain(&mut changes), [UpdateEvent::ShowWindow]);
        assert_eq!(rig.update.phase(), waiting);
        assert_eq!(rig.backend.calls(), ["check"]);
    }
}
