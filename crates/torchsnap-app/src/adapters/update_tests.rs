// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;
use torchsnap_base::error::find_source;
use torchsnap_base::settings::keys::{SettingKey as _, UpdatesSkippedVersion};
use torchsnap_base::settings::store::{Durability, FileSettingsStore};
use torchsnap_updates::download::DownloadError;
use torchsnap_updates::failure_sentence;
use torchsnap_updates::marker;
use torchsnap_updates::state::{Available, FailedStep};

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
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("empty store"),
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
        .push_check(Ok(CheckOutcome::Available(Box::new(offer("0.17.0")))));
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
        .push_check(Ok(CheckOutcome::Available(Box::new(offer("0.17.0")))));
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
        .push_check(Ok(CheckOutcome::Available(Box::new(offer("0.17.0")))));
    rig.backend.script_install(
        vec![],
        Err(InstallError::Replace("Operation not permitted".into())),
    );
    rig.update.check(Trigger::Manual);

    let outcome = rig.update.install(Some("0.17.0"));

    assert_eq!(outcome, InstallOutcome::Failed);
    assert!(
        matches!(
            rig.update.phase(),
            Phase::Failed { step: FailedStep::Install, ref error, .. }
                if failure_sentence(error).contains("could not replace itself")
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
        .push_check(Ok(CheckOutcome::Available(Box::new(offer("0.17.0")))));
    rig.update.check(Trigger::Manual);

    rig.update.skip("0.17.0");

    assert_eq!(rig.update.phase(), Phase::Idle);
    assert_eq!(
        rig.settings.get(UpdatesSkippedVersion::KEY),
        Some(json!("0.17.0"))
    );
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
        .push_check(Ok(CheckOutcome::Available(Box::new(offer("0.17.0")))));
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
        .push_check(Ok(CheckOutcome::Available(Box::new(offer("0.17.0")))));
    rig.update.check(Trigger::Manual);
    let mut changes = rig.update.changes();
    let waiting = rig.update.phase();

    rig.update.check(Trigger::Manual);

    assert_eq!(drain(&mut changes), [UpdateEvent::ShowWindow]);
    assert_eq!(rig.update.phase(), waiting);
    assert_eq!(rig.backend.calls(), ["check"]);
}
