// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide handles every part of the app may read: the platform
//! services, the process-wide models and what runs at quit. `MainThread`
//! is a global of its own, since it exists before this state (start
//! steps 9 and 10).
//!
//! The quit path (section 5.6 of the architecture). GPUI gives async quit
//! hooks 200 ms and then cuts them, so [`shutdown`] runs synchronously in
//! the quit observer's body and blocks the main thread until it is done:
//! a gadget that takes long to disable delays the quit instead of losing
//! its data.

use gpui::{App, Entity, Global};
use torchsnap_core::error::Chain;
use torchsnap_platform::Platform;

use crate::bridge::main_thread::MainThread;
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;

/// Work to run once before the process quits.
pub type Shutdown = Box<dyn FnOnce()>;

/// The process-wide models of section 5.2.
#[derive(Clone)]
pub struct Models {
    pub settings: Entity<SettingsModel>,
    pub gadgets: Entity<GadgetsModel>,
    pub launcher_session: Entity<LauncherSession>,
}

pub struct AppState {
    pub platform: Platform,
    /// Core's shutdown: website metadata, gadgets, the control socket.
    pub on_quit: Option<Shutdown>,
    /// Set by start step 14.
    pub models: Option<Models>,
    shut_down: bool,
}

impl Global for AppState {}

impl AppState {
    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            on_quit: None,
            models: None,
            shut_down: false,
        }
    }
}

/// The process-wide models. Panics before start step 14, when no window
/// can exist yet.
pub fn models(cx: &App) -> Models {
    cx.global::<AppState>()
        .models
        .clone()
        .expect("the models exist from start step 14 on")
}

/// Runs the shutdown once, from whichever quit comes first: the tray's or
/// the host's quit through [`quit`], or GPUI's own quit observer.
pub fn install_quit_hook(cx: &mut App) {
    cx.on_app_quit(|cx| {
        shutdown(cx);
        async {}
    })
    .detach();
}

/// Ends the process after the shutdown.
pub fn quit(cx: &mut App) {
    shutdown(cx);
    cx.quit();
}

/// Stops the app's side of every crossing, writes what the settings model
/// still holds, shuts core down and gives the single-instance endpoint
/// up. Runs once; later calls do nothing.
pub fn shutdown(cx: &mut App) {
    // Before anything else, so a host call from a gadget that is shutting
    // down fails at once instead of waiting for a main thread that is
    // busy right here.
    if let Some(main_thread) = cx.try_global::<MainThread>() {
        main_thread.begin_closing();
    }
    if !cx.has_global::<AppState>() {
        return;
    }
    let state = cx.global_mut::<AppState>();
    if std::mem::replace(&mut state.shut_down, true) {
        return;
    }
    let settings = state.models.as_ref().map(|models| models.settings.clone());
    let on_quit = state.on_quit.take();

    if let Some(settings) = settings
        && let Err(error) = settings.update(cx, |settings, _| settings.flush_blocking())
    {
        log::error!("the last settings changes were not saved: {error}");
    }
    if let Some(on_quit) = on_quit {
        on_quit();
    }
    if let Err(error) = cx.global::<AppState>().platform.single_instance.release() {
        log::warn!(
            "the single-instance endpoint stays behind: {}",
            Chain(&error)
        );
    }
    // Last, so the records above reach the log file before the process ends.
    log::logger().flush();
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::Duration;

    use gpui::{AppContext as _, TestAppContext};
    use serde_json::json;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::bridge::call::BlockingPool;
    use crate::bridge::main_thread::BridgeError;
    use crate::ports::gadgets::GadgetsPort;
    use crate::ports::settings::SettingsPort;
    use crate::test_support::gadgets::FakeGadgets;
    use crate::test_support::settings::FakeSettings;

    struct Rig {
        fake: Fake,
        settings: Arc<FakeSettings>,
        main_thread: MainThread,
        shutdowns: Rc<Cell<usize>>,
    }

    /// The app state with a fake platform and fake ports, the models
    /// built, and `on_quit` standing in for core's shutdown: it takes as
    /// long as a gadget whose `disable()` needs 300 ms.
    fn rig(cx: &mut TestAppContext) -> Rig {
        let fake = Fake::new();
        let settings = FakeSettings::new([]);
        let settings_port: Arc<dyn SettingsPort> = settings.clone();
        let gadgets_port: Arc<dyn GadgetsPort> = FakeGadgets::new(Vec::new());
        let (main_thread, _recorder) = MainThread::recording();
        let shutdowns = Rc::new(Cell::new(0));
        let counter = shutdowns.clone();
        cx.update(|cx| {
            cx.set_global(main_thread.clone());
            let mut state = AppState::new(fake.platform());
            state.on_quit = Some(Box::new(move || {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "stands in for a gadget whose disable blocks for 300 ms"
                )]
                std::thread::sleep(Duration::from_millis(300));
                counter.set(counter.get() + 1);
            }));
            let settings = cx
                .new(|cx| SettingsModel::with_pool(settings_port, BlockingPool::TestExecutor, cx));
            let gadgets = cx.new(|cx| {
                GadgetsModel::with_pool(
                    gadgets_port,
                    settings.clone(),
                    BlockingPool::TestExecutor,
                    cx,
                )
            });
            let launcher_session = cx.new(|_| LauncherSession::default());
            state.models = Some(Models {
                settings,
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
            install_quit_hook(cx);
        });
        Rig {
            fake,
            settings,
            main_thread,
            shutdowns,
        }
    }

    #[gpui::test]
    fn quit_waits_for_a_slow_gadget_flushes_settings_and_releases_the_endpoint(
        cx: &mut TestAppContext,
    ) {
        let rig = rig(cx);
        cx.update(|cx| {
            models(cx).settings.update(cx, |settings, cx| {
                settings.set_raw("mascotMode", json!("off"), cx);
            });
        });

        // GPUI's own quit: its observers get 200 ms, the disable 300 ms.
        cx.quit();

        assert_eq!(rig.shutdowns.get(), 1, "the disable finished");
        assert_eq!(rig.settings.stored("mascotMode"), Some(json!("off")));
        assert!(
            rig.fake
                .calls()
                .contains(&"SingleInstance::release".to_owned())
        );
        assert!(rig.main_thread.is_closing());
        let late = std::thread::spawn(move || rig.main_thread.ask(|_| ()))
            .join()
            .expect("the asker did not panic");
        assert_eq!(late, Err(BridgeError::ShuttingDown));
    }

    #[gpui::test]
    fn quit_saves_again_what_an_earlier_failed_save_left(cx: &mut TestAppContext) {
        let rig = rig(cx);
        rig.settings.fail_saves();
        cx.update(|cx| {
            models(cx).settings.update(cx, |settings, cx| {
                settings.set_raw("mascotMode", json!("off"), cx);
            });
        });
        // The save fails; the user changes nothing more.
        cx.executor()
            .advance_clock(crate::models::settings::QUIET_PERIOD);
        cx.run_until_parked();
        assert_eq!(rig.settings.writes().len(), 1);
        rig.settings.heal_saves();

        cx.quit();

        assert_eq!(rig.settings.writes().len(), 2, "quit tries the save again");
    }

    #[gpui::test]
    fn the_shutdown_runs_once_however_often_quit_comes(cx: &mut TestAppContext) {
        let rig = rig(cx);
        cx.update(quit);
        cx.update(shutdown);
        cx.quit();
        assert_eq!(rig.shutdowns.get(), 1);
        let releases = rig
            .fake
            .calls()
            .iter()
            .filter(|call| *call == "SingleInstance::release")
            .count();
        assert_eq!(releases, 1);
    }

    #[gpui::test]
    fn a_shutdown_before_the_state_exists_does_nothing(cx: &mut TestAppContext) {
        cx.update(shutdown);
    }
}
