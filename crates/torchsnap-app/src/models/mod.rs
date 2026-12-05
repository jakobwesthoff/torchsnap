// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide models (section 5.2 of the architecture). A model
//! that lives with one window belongs to that window's module.

pub mod gadgets;
pub mod install;
pub mod launcher_session;
pub mod login_item;
pub mod maintenance;
pub mod settings;
pub mod shortcuts;
pub mod update;

use std::sync::Arc;

use gpui::{App, AppContext as _};

use crate::app_state::{AppState, Models};
use crate::ports::gadgets::GadgetsPort;
use crate::ports::settings::SettingsPort;

/// Builds the process-wide models (start step 14) into `AppState`.
pub fn init(settings: Arc<dyn SettingsPort>, gadgets: Arc<dyn GadgetsPort>, cx: &mut App) {
    let settings = settings::new(settings, cx);
    let gadgets = gadgets::new(gadgets, settings.clone(), cx);
    let launcher_session = cx.new(|_| launcher_session::LauncherSession::default());
    cx.global_mut::<AppState>().models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
}
