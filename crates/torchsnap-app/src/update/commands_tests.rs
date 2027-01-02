// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use gpui::TestAppContext;
use torchsnap_base::error::SharedError;
use torchsnap_updates::backend::InstallError;
use torchsnap_updates::download::DownloadError;
use torchsnap_updates::state::{Available, FailedStep, InstallOutcome};

use super::*;
use crate::bridge::call::BlockingPool;
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::update::FakeUpdate;

fn available(location_problem: Option<LocationProblem>) -> Phase {
    Phase::Available(Available {
        installed: "0.16.0".into(),
        version: "0.17.0".into(),
        releases: vec![],
        pending_gadget_changes: 2,
        location_problem,
        download_url: String::new(),
    })
}

fn rig(phase: Phase, cx: &mut TestAppContext) -> Arc<FakeUpdate> {
    let fake = FakeUpdate::new(phase);
    let port: Arc<dyn crate::ports::update::UpdatePort> = fake.clone();
    cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        super::super::init_with(port, settings, BlockingPool::TEST_EXECUTOR, |_| {}, cx);
    });
    fake
}

#[test]
fn every_phase_has_a_state_and_its_fields() {
    let cases = [
        (Phase::Idle, json!({"state": "idle"})),
        (Phase::Checking, json!({"state": "checking"})),
        (
            Phase::UpToDate {
                installed: "0.16.0".into(),
            },
            json!({"state": "up_to_date", "installed": "0.16.0"}),
        ),
        (
            available(None),
            json!({
                "state": "available", "installed": "0.16.0", "version": "0.17.0",
                "pending_gadget_changes": 2, "can_install": true, "location_problem": null,
            }),
        ),
        (
            available(Some(LocationProblem::Translocated)),
            json!({
                "state": "available", "installed": "0.16.0", "version": "0.17.0",
                "pending_gadget_changes": 2, "can_install": false,
                "location_problem": "translocated",
            }),
        ),
        (
            available(Some(LocationProblem::ReadOnlyVolume)),
            json!({
                "state": "available", "installed": "0.16.0", "version": "0.17.0",
                "pending_gadget_changes": 2, "can_install": false,
                "location_problem": "read_only_volume",
            }),
        ),
        (
            available(Some(LocationProblem::NotWritable)),
            json!({
                "state": "available", "installed": "0.16.0", "version": "0.17.0",
                "pending_gadget_changes": 2, "can_install": false,
                "location_problem": "not_writable",
            }),
        ),
        (
            available(Some(LocationProblem::NoAtomicSwap)),
            json!({
                "state": "available", "installed": "0.16.0", "version": "0.17.0",
                "pending_gadget_changes": 2, "can_install": false,
                "location_problem": "no_atomic_swap",
            }),
        ),
        (
            available(Some(LocationProblem::NoInstaller)),
            json!({
                "state": "available", "installed": "0.16.0", "version": "0.17.0",
                "pending_gadget_changes": 2, "can_install": false,
                "location_problem": "no_installer",
            }),
        ),
        (
            Phase::Unsupported {
                version: "0.17.0".into(),
                needs_macos: "14.0".into(),
            },
            json!({"state": "unsupported", "version": "0.17.0", "needs_macos": "14.0"}),
        ),
        (
            Phase::Downloading {
                version: "0.17.0".into(),
                downloaded: 10,
                total: None,
            },
            json!({"state": "downloading", "version": "0.17.0", "downloaded": 10, "total": null}),
        ),
        (
            Phase::Installing {
                version: "0.17.0".into(),
            },
            json!({"state": "installing", "version": "0.17.0"}),
        ),
        (
            Phase::Failed {
                step: FailedStep::Download,
                error: SharedError::new(InstallError::Download {
                    host: None,
                    source: DownloadError::Transport("dns error".into()),
                }),
                download_url: Some("https://example.invalid/Torchsnap.dmg".into()),
            },
            json!({
                "state": "failed", "step": "download",
                "message": "Torchsnap could not download the update. \
                        Check the internet connection and try again later.",
                "detail": "Torchsnap could not download the update. \
                        Check the internet connection and try again later.\n\
                        the transfer failed: dns error",
            }),
        ),
    ];
    for (phase, expected) in cases {
        assert_eq!(phase_json(&phase), expected, "{phase:?}");
    }
}

#[gpui::test]
fn registering_twice_keeps_the_app_alive(cx: &mut TestAppContext) {
    // The registry's lookup is private to the control host, whose own
    // tests cover dispatch; here the commands only have to register.
    cx.update(|cx| {
        register(cx);
        register(cx);
    });
}

#[test]
fn the_three_commands_are_named_as_the_architecture_lists_them() {
    let names: Vec<&str> = COMMANDS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["update.check", "update.install", "update.status"]);
}

#[gpui::test]
fn status_answers_the_current_phase_and_starts_nothing(cx: &mut TestAppContext) {
    let fake = rig(available(None), cx);
    let reply = cx.update(status);
    assert_eq!(reply["state"], "available");
    assert!(fake.calls().is_empty());
}

#[gpui::test]
fn check_starts_a_manual_check_and_answers_with_a_phase(cx: &mut TestAppContext) {
    let fake = rig(Phase::Idle, cx);
    let reply = cx.update(check);
    cx.run_until_parked();
    assert_eq!(fake.calls(), ["check Manual"]);
    assert_eq!(reply["state"], "idle", "the phase when the check began");
}

#[gpui::test]
fn install_starts_the_install_and_answers_with_a_phase(cx: &mut TestAppContext) {
    let fake = rig(available(None), cx);
    fake.set_install_outcome(InstallOutcome::Failed);
    let reply = cx.update(install);
    cx.run_until_parked();
    assert_eq!(fake.calls(), ["install"]);
    assert_eq!(fake.versions(), [Some("0.17.0".to_owned())]);
    assert_eq!(reply["state"], "available");
}

#[gpui::test]
fn the_reply_follows_the_phase_the_machine_announces(cx: &mut TestAppContext) {
    let fake = rig(Phase::Idle, cx);
    fake.announce_phase(Phase::Checking);
    cx.run_until_parked();
    assert_eq!(cx.update(status)["state"], "checking");
}
