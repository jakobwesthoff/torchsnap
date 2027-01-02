// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide `UpdateModel` and the updater around it. [`commands`]
//! offers it on the control channel and [`mod@verify_mode`] checks an archive
//! for the release build. The functions the start and the windows call are
//! re-exported here.

pub mod commands;
mod updater;
pub mod verify_mode;

use gpui::{App, Entity, Global};

use crate::models::update::UpdateModel;

pub use updater::{
    check_for_updates, init, init_with, run_schedule, start_schedule, take_marker,
    take_marker_with, verify_mode,
};

struct UpdateGlobal(Entity<UpdateModel>);

impl Global for UpdateGlobal {}

/// The update model. Panics before the `feature_models` step of the start.
pub fn model(cx: &App) -> Entity<UpdateModel> {
    cx.global::<UpdateGlobal>().0.clone()
}

/// The update model, `None` before the `feature_models` step or when core did
/// not start.
pub fn try_model(cx: &App) -> Option<Entity<UpdateModel>> {
    cx.try_global::<UpdateGlobal>()
        .map(|global| global.0.clone())
}
