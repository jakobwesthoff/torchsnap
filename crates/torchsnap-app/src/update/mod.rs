// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update model and the start-up steps of the updater.
//!
//! TODO: R8m fills every function here.

pub mod verify_mode;

use gpui::App;

/// The hidden `--verify-update` mode of `release-build`: verifies an
/// archive with the compiled-in key. Returns the exit code when this run
/// is that mode, before any other start step.
pub fn verify_mode() -> Option<i32> {
    verify_mode::run()
}

/// Builds the update model.
pub fn init(_cx: &mut App) {}

/// Takes `.show-launcher-after-update` and shows the launcher once.
pub fn take_marker(_cx: &mut App) {}

/// Starts the automatic checks, after the welcome's first-check delay.
pub fn start_schedule(_cx: &mut App) {}
