// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install model and the start-up steps of gadget installation.
//!
//! TODO: S5 builds the model; S6 fills the start-up steps.

use gpui::App;

/// Before the gadget host starts: processes uninstall markers, sweeps
/// backups and staging, takes the reopen marker.
pub fn startup(_cx: &mut App) {}

/// Builds the install model.
pub fn init(_cx: &mut App) {}

/// Hands archive paths buffered by `OpenIntake` to the install queue.
pub fn attach_intake(_cx: &mut App) {}

/// Opens Settings on the Gadgets page when start-up took a reopen
/// marker.
pub fn reopen(_cx: &mut App) {}
