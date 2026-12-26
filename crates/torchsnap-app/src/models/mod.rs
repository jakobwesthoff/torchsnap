// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide models (section 5.2 of the architecture). A model
//! that lives with one window belongs to that window's module.

pub mod app_pool;
pub mod decode_job;
pub mod gadgets;
pub mod install;
pub mod launcher_jobs;
pub mod launcher_session;
pub mod login_item;
pub mod maintenance;
pub mod opener_jobs;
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
    if let Some(moved_to) = crate::adapters::core::recovered_settings(cx) {
        launcher_session.update(cx, |session, cx| {
            session.set_settings_recovery(moved_to, cx)
        });
    }
    reset_dismissal_on_save(&settings, &launcher_session, cx);
    forget_solved_problems(&gadgets, &launcher_session, cx);
    cx.global_mut::<AppState>().models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
}

/// A successful save ends a failure, so the next one is shown even to a
/// user who dismissed the launcher's notice for this one.
pub fn reset_dismissal_on_save(
    settings: &gpui::Entity<settings::SettingsModel>,
    session: &gpui::Entity<launcher_session::LauncherSession>,
    cx: &mut App,
) {
    let session = session.clone();
    cx.subscribe(settings, move |_, _: &settings::SettingsSaved, cx| {
        session.update(cx, |session, cx| {
            session.set_save_failure_dismissed(false, cx);
        });
    })
    .detach();
}

/// A gadget that starts again leaves the dismissed problems, so a later
/// failure of it shows anew. This runs without a launcher window: opening
/// Settings, where a gadget is turned off and on, hides the launcher.
pub fn forget_solved_problems(
    gadgets: &gpui::Entity<gadgets::GadgetsModel>,
    session: &gpui::Entity<launcher_session::LauncherSession>,
    cx: &mut App,
) {
    let session = session.clone();
    cx.observe(gadgets, move |gadgets, cx| {
        let present = gadgets.read(cx).problem_keys();
        session.update(cx, |session, cx| {
            session.forget_solved_problems(&present, cx);
        });
    })
    .detach();
}

#[cfg(test)]
mod tests;
