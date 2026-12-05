// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide models (section 5.2 of the architecture). A model
//! that lives with one window belongs to that window's module.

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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui::TestAppContext;
    use torchsnap_platform::Platform;

    use super::*;
    use crate::adapters::core::SettingsRecovery;
    use crate::test_support::gadgets::FakeGadgets;
    use crate::test_support::settings::FakeSettings;

    fn init_models(cx: &mut TestAppContext) -> Option<PathBuf> {
        cx.update(|cx| {
            cx.set_global(AppState::new(Platform::unsupported()));
            init(FakeSettings::new([]), FakeGadgets::new(Vec::new()), cx);
            let session = crate::app_state::models(cx).launcher_session;
            session
                .read(cx)
                .settings_recovery()
                .map(std::path::Path::to_owned)
        })
    }

    #[gpui::test]
    fn the_session_starts_with_the_recovery_of_the_open_store_step(cx: &mut TestAppContext) {
        let moved = PathBuf::from("/data/settings.json.broken-20261117-101500");
        cx.update(|cx| cx.set_global(SettingsRecovery(moved.clone())));

        assert_eq!(init_models(cx), Some(moved));
    }

    #[gpui::test]
    fn a_successful_save_makes_a_dismissed_save_failure_show_again(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(AppState::new(Platform::unsupported()));
            init(FakeSettings::new([]), FakeGadgets::new(Vec::new()), cx);
            let models = crate::app_state::models(cx);
            models.launcher_session.update(cx, |session, cx| {
                session.set_save_failure_dismissed(true, cx)
            });
            models
                .settings
                .update(cx, |_, cx| cx.emit(settings::SettingsSaved));
        });
        let dismissed = cx.update(|cx| {
            crate::app_state::models(cx)
                .launcher_session
                .read(cx)
                .save_failure_dismissed()
        });
        assert!(!dismissed, "the end of a failure resets the dismissal");
    }

    #[gpui::test]
    fn without_a_recovery_the_session_has_none(cx: &mut TestAppContext) {
        assert_eq!(init_models(cx), None);
    }
}
