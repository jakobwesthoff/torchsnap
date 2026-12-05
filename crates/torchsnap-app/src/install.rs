// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install model and the start-up steps of gadget installation.
//!
//! TODO: S5 builds the model; S6 fills the start-up steps.

use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global};

use crate::models::install::InstallModel;
use crate::ports::install::InstallPort;

struct Install(Entity<InstallModel>);

impl Global for Install {}

/// Before the gadget host starts: processes uninstall markers, sweeps
/// backups and staging, takes the reopen marker.
pub fn startup(_cx: &mut App) {}

/// Builds the install model over `port` (start step 13).
pub fn init(port: Arc<dyn InstallPort>, cx: &mut App) {
    let model = cx.new(|cx| InstallModel::new(port, cx));
    provide(model, cx);
}

/// Makes `model` the process-wide install model. Tests pass one over a
/// fake port.
pub fn provide(model: Entity<InstallModel>, cx: &mut App) {
    cx.set_global(Install(model));
}

/// The install model. Panics before start step 13, when no window that
/// shows installs can exist yet.
pub fn model(cx: &App) -> Entity<InstallModel> {
    cx.global::<Install>().0.clone()
}

/// The install model once it exists. A window test that does not care
/// about installs builds none.
pub fn try_model(cx: &App) -> Option<Entity<InstallModel>> {
    cx.try_global::<Install>().map(|install| install.0.clone())
}

/// Hands archive paths buffered by `OpenIntake` to the install queue.
pub fn attach_intake(_cx: &mut App) {}

/// Opens Settings on the Gadgets page when start-up took a reopen
/// marker.
pub fn reopen(_cx: &mut App) {}
