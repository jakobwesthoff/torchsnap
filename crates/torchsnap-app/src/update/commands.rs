// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The control commands `update.check`, `update.install` and
//! `update.status`.
//!
//! Each handler runs on the main thread and answers with the update
//! `Phase` as JSON. The commands only start work: a check that has just
//! begun may still read as its previous phase, so the rehearsal polls
//! `update.status` until the phase it waits for shows up.

use gpui::App;
use serde_json::{Value, json};
use torchsnap_core::updates::location::LocationProblem;
use torchsnap_core::updates::state::Phase;
use torchsnap_core::updates::{failure_detail, failure_sentence};

use super::model;
use crate::adapters::control_host::register_command;

/// Adds the three commands to the control channel. They run on the main
/// thread and ignore their params.
pub fn register(cx: &mut App) {
    for (name, handler) in COMMANDS {
        register_command(name, move |_params, cx| Ok(handler(cx)), cx);
    }
}

/// A control command: runs on the main thread, answers with JSON.
pub type Handler = fn(&mut App) -> Value;

/// The command names with their handlers.
pub const COMMANDS: [(&str, Handler); 3] = [
    ("update.check", check),
    ("update.install", install),
    ("update.status", status),
];

/// Starts a manual check and answers with the phase right after.
pub fn check(cx: &mut App) -> Value {
    let model = model(cx);
    model.update(cx, |model, cx| model.check_now(cx));
    phase_of(&model, cx)
}

/// Starts the install of the offered update and answers with the phase
/// right after. An install without an offer changes nothing.
pub fn install(cx: &mut App) -> Value {
    let model = model(cx);
    model.update(cx, |model, cx| model.install(cx));
    phase_of(&model, cx)
}

pub fn status(cx: &mut App) -> Value {
    let model = model(cx);
    phase_of(&model, cx)
}

fn phase_of(model: &gpui::Entity<crate::models::update::UpdateModel>, cx: &App) -> Value {
    phase_json(model.read(cx).phase())
}

/// `{"state": ...}` with the fields of that state, named as the window
/// shows them.
pub fn phase_json(phase: &Phase) -> Value {
    match phase {
        Phase::Idle => json!({ "state": "idle" }),
        Phase::Checking => json!({ "state": "checking" }),
        Phase::UpToDate { installed } => json!({ "state": "upToDate", "installed": installed }),
        Phase::Available(available) => json!({
            "state": "available",
            "installed": available.installed,
            "version": available.version,
            "pendingGadgetChanges": available.pending_gadget_changes,
            "canInstall": available.location_problem.is_none(),
            "locationProblem": available.location_problem.map(location_problem_name),
        }),
        Phase::Unsupported {
            version,
            needs_macos,
        } => json!({ "state": "unsupported", "version": version, "needsMacos": needs_macos }),
        Phase::Downloading {
            version,
            downloaded,
            total,
        } => json!({
            "state": "downloading",
            "version": version,
            "downloaded": downloaded,
            "total": total,
        }),
        Phase::Installing { version } => json!({ "state": "installing", "version": version }),
        Phase::Failed { step, error } => json!({
            "state": "failed",
            "step": step.name(),
            "message": failure_sentence(error),
            "detail": failure_detail(error),
        }),
    }
}

fn location_problem_name(problem: LocationProblem) -> &'static str {
    match problem {
        LocationProblem::NotInBundle => "notInBundle",
        LocationProblem::DiskImage => "diskImage",
        LocationProblem::ReadOnlyVolume => "readOnlyVolume",
        LocationProblem::Translocated => "translocated",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::TestAppContext;
    use torchsnap_core::error::SharedError;
    use torchsnap_core::updates::backend::InstallError;
    use torchsnap_core::updates::download::DownloadError;
    use torchsnap_core::updates::state::{Available, FailedStep, InstallOutcome};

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
            super::super::init_with(port, settings, BlockingPool::TestExecutor, |_| {}, cx);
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
                json!({"state": "upToDate", "installed": "0.16.0"}),
            ),
            (
                available(None),
                json!({
                    "state": "available", "installed": "0.16.0", "version": "0.17.0",
                    "pendingGadgetChanges": 2, "canInstall": true, "locationProblem": null,
                }),
            ),
            (
                available(Some(LocationProblem::Translocated)),
                json!({
                    "state": "available", "installed": "0.16.0", "version": "0.17.0",
                    "pendingGadgetChanges": 2, "canInstall": false,
                    "locationProblem": "translocated",
                }),
            ),
            (
                available(Some(LocationProblem::ReadOnlyVolume)),
                json!({
                    "state": "available", "installed": "0.16.0", "version": "0.17.0",
                    "pendingGadgetChanges": 2, "canInstall": false,
                    "locationProblem": "readOnlyVolume",
                }),
            ),
            (
                Phase::Unsupported {
                    version: "0.17.0".into(),
                    needs_macos: "14.0".into(),
                },
                json!({"state": "unsupported", "version": "0.17.0", "needsMacos": "14.0"}),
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
}
