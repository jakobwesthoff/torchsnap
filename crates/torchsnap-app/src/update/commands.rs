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
use torchsnap_updates::location::LocationProblem;
use torchsnap_updates::state::Phase;
use torchsnap_updates::{failure_detail, failure_sentence};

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
        LocationProblem::NotWritable => "notWritable",
        LocationProblem::NoAtomicSwap => "noAtomicSwap",
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
