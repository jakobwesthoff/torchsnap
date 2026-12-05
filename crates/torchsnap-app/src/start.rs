// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The start order inside GPUI's run closure (architecture section 5.6,
//! steps 6 to 22). Each step calls one owner function; an owner fills its
//! function and touches no other step. The steps before the run closure
//! (update verify mode, single-instance guard, the application builder)
//! are in `main.rs`.

use std::sync::Arc;

use gpui::App;

use crate::adapters;
use crate::app_state::{self, AppState};
use crate::bridge::main_thread::{self, MainThread};
use crate::ports::console::ConsolePort;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::install::InstallPort;
use crate::ports::launcher::LauncherPort;
use crate::ports::maintenance::MaintenancePort;
use crate::ports::settings::SettingsPort;
use crate::ports::shortcuts::ShortcutsPort;
use crate::ports::welcome::WelcomePort;
use crate::{install, keymap, models, platform, shortcuts, tray, update, welcome, windows};

/// One method per start step, in the order [`run`] calls them.
pub trait StartSteps {
    fn assets(&mut self, cx: &mut App);
    fn theme(&mut self, cx: &mut App);
    fn log(&mut self, cx: &mut App);
    fn main_thread(&mut self, cx: &mut App);
    fn platform(&mut self, cx: &mut App);
    fn open_store(&mut self, cx: &mut App);
    /// Builds the console collector from the stored setting, before any
    /// step that can log.
    fn console(&mut self, cx: &mut App);
    fn install_startup(&mut self, cx: &mut App);
    /// Returns `false` when core did not start; the app cannot run then.
    fn core(&mut self, cx: &mut App) -> bool;
    fn models(&mut self, cx: &mut App);
    fn windows(&mut self, cx: &mut App);
    fn feature_models(&mut self, cx: &mut App);
    fn keymap(&mut self, cx: &mut App);
    fn tray(&mut self, cx: &mut App);
    fn attach_intake(&mut self, cx: &mut App);
    fn reopen_settings(&mut self, cx: &mut App);
    fn update_marker(&mut self, cx: &mut App);
    fn welcome(&mut self, cx: &mut App);
    fn update_schedule(&mut self, cx: &mut App);
}

/// Runs every step in order. Returns `false` when the app cannot run.
pub fn run(steps: &mut impl StartSteps, cx: &mut App) -> bool {
    steps.assets(cx);
    steps.theme(cx);
    steps.log(cx);
    steps.main_thread(cx);
    steps.platform(cx);
    steps.open_store(cx);
    steps.console(cx);
    steps.install_startup(cx);
    if !steps.core(cx) {
        return false;
    }
    steps.models(cx);
    steps.windows(cx);
    steps.feature_models(cx);
    steps.keymap(cx);
    steps.tray(cx);
    steps.attach_intake(cx);
    steps.reopen_settings(cx);
    steps.update_marker(cx);
    steps.welcome(cx);
    steps.update_schedule(cx);
    true
}

/// The steps of the real app. Core's ports wait here from the core step
/// to the steps that build the models and the launcher.
#[derive(Default)]
pub struct AppStart {
    launcher: Option<Arc<dyn LauncherPort>>,
    settings: Option<Arc<dyn SettingsPort>>,
    gadgets: Option<Arc<dyn GadgetsPort>>,
    console: Option<Arc<dyn ConsolePort>>,
    shortcuts: Option<Arc<dyn ShortcutsPort>>,
    welcome: Option<Arc<dyn WelcomePort>>,
    install: Option<Arc<dyn InstallPort>>,
    maintenance: Option<Arc<dyn MaintenancePort>>,
}

impl StartSteps for AppStart {
    fn assets(&mut self, cx: &mut App) {
        torchsnap_ui::assets::init(cx);
    }

    fn theme(&mut self, cx: &mut App) {
        torchsnap_ui::theme::init(cx);
        platform::sync_reduce_motion(cx);
    }

    fn log(&mut self, _cx: &mut App) {
        crate::log::init();
        crate::log::attach_file_in_app_logs(crate::adapters::core::APP_IDENTIFIER);
        crate::crash::install_in_app_data(crate::adapters::core::APP_IDENTIFIER);
    }

    fn main_thread(&mut self, cx: &mut App) {
        main_thread::init(cx);
    }

    fn platform(&mut self, cx: &mut App) {
        platform::init(cx);
    }

    fn open_store(&mut self, cx: &mut App) {
        adapters::core::open_store(cx);
    }

    fn console(&mut self, cx: &mut App) {
        adapters::console::start(cx);
    }

    fn install_startup(&mut self, cx: &mut App) {
        install::startup(cx);
    }

    fn core(&mut self, cx: &mut App) -> bool {
        let main_thread = cx.global::<MainThread>().clone();
        let platform = cx.global::<AppState>().platform.clone();
        let hotkeys = cx.global::<platform::Hotkeys>().0.clone();
        match adapters::core::start(main_thread, platform, hotkeys, cx) {
            Ok(core) => {
                self.launcher = Some(core.launcher);
                self.settings = Some(core.settings);
                self.gadgets = Some(core.gadgets);
                self.console = Some(core.console);
                self.shortcuts = Some(core.shortcuts);
                self.welcome = Some(core.welcome);
                self.install = Some(core.install);
                self.maintenance = Some(core.maintenance);
                cx.global_mut::<AppState>().on_quit = Some(core.shutdown);
                app_state::install_quit_hook(cx);
                true
            }
            Err(error) => {
                log::error!("the core did not start: {error:#}");
                false
            }
        }
    }

    fn models(&mut self, cx: &mut App) {
        // The core step stored both ports, or the start ended there.
        if let (Some(settings), Some(gadgets)) = (self.settings.take(), self.gadgets.take()) {
            models::init(settings, gadgets, cx);
        }
    }

    fn windows(&mut self, cx: &mut App) {
        if let Some(launcher) = self.launcher.clone() {
            let models = app_state::models(cx);
            windows::launcher::init(
                launcher,
                models.launcher_session,
                models.settings,
                models.gadgets,
                cx,
            );
        }
        windows::settings::init(cx);
        windows::update::init(cx);
        if let Some(console) = self.console.take() {
            windows::console::init(console, cx);
        }
        if let Some(port) = self.welcome.take() {
            welcome::init(port, cx);
            windows::welcome::init(cx);
        }
    }

    fn feature_models(&mut self, cx: &mut App) {
        if let Some(port) = self.shortcuts.take() {
            shortcuts::init(port, cx);
        }
        if let Some(port) = self.install.take() {
            install::init(port, cx);
        }
        if let Some(port) = self.maintenance.take() {
            models::maintenance::init(port, cx);
        }
        update::init(cx);
    }

    fn keymap(&mut self, cx: &mut App) {
        keymap::init(cx);
    }

    fn tray(&mut self, cx: &mut App) {
        tray::init(cx);
    }

    fn attach_intake(&mut self, cx: &mut App) {
        install::attach_intake(cx);
    }

    fn reopen_settings(&mut self, cx: &mut App) {
        install::reopen(cx);
    }

    fn update_marker(&mut self, cx: &mut App) {
        update::take_marker(cx);
    }

    fn welcome(&mut self, cx: &mut App) {
        welcome::maybe_open(cx);
    }

    fn update_schedule(&mut self, cx: &mut App) {
        update::start_schedule(cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    /// Records the name of each step; `core` answers as set.
    struct Recording {
        steps: Vec<&'static str>,
        core_starts: bool,
    }

    impl StartSteps for Recording {
        fn assets(&mut self, _: &mut App) {
            self.steps.push("assets");
        }
        fn theme(&mut self, _: &mut App) {
            self.steps.push("theme");
        }
        fn log(&mut self, _: &mut App) {
            self.steps.push("log");
        }
        fn main_thread(&mut self, _: &mut App) {
            self.steps.push("main_thread");
        }
        fn platform(&mut self, _: &mut App) {
            self.steps.push("platform");
        }
        fn open_store(&mut self, _: &mut App) {
            self.steps.push("open_store");
        }
        fn console(&mut self, _: &mut App) {
            self.steps.push("console");
        }
        fn install_startup(&mut self, _: &mut App) {
            self.steps.push("install_startup");
        }
        fn core(&mut self, _: &mut App) -> bool {
            self.steps.push("core");
            self.core_starts
        }
        fn models(&mut self, _: &mut App) {
            self.steps.push("models");
        }
        fn windows(&mut self, _: &mut App) {
            self.steps.push("windows");
        }
        fn feature_models(&mut self, _: &mut App) {
            self.steps.push("feature_models");
        }
        fn keymap(&mut self, _: &mut App) {
            self.steps.push("keymap");
        }
        fn tray(&mut self, _: &mut App) {
            self.steps.push("tray");
        }
        fn attach_intake(&mut self, _: &mut App) {
            self.steps.push("attach_intake");
        }
        fn reopen_settings(&mut self, _: &mut App) {
            self.steps.push("reopen_settings");
        }
        fn update_marker(&mut self, _: &mut App) {
            self.steps.push("update_marker");
        }
        fn welcome(&mut self, _: &mut App) {
            self.steps.push("welcome");
        }
        fn update_schedule(&mut self, _: &mut App) {
            self.steps.push("update_schedule");
        }
    }

    #[gpui::test]
    fn the_steps_run_in_the_order_of_the_architecture(cx: &mut TestAppContext) {
        let mut steps = Recording {
            steps: Vec::new(),
            core_starts: true,
        };
        assert!(cx.update(|cx| run(&mut steps, cx)));
        assert_eq!(
            steps.steps,
            [
                "assets",
                "theme",
                "log",
                "main_thread",
                "platform",
                "open_store",
                "console",
                "install_startup",
                "core",
                "models",
                "windows",
                "feature_models",
                "keymap",
                "tray",
                "attach_intake",
                "reopen_settings",
                "update_marker",
                "welcome",
                "update_schedule",
            ]
        );
    }

    #[gpui::test]
    fn nothing_after_core_runs_when_core_fails(cx: &mut TestAppContext) {
        let mut steps = Recording {
            steps: Vec::new(),
            core_starts: false,
        };
        assert!(!cx.update(|cx| run(&mut steps, cx)));
        assert_eq!(steps.steps.last(), Some(&"core"));
    }
}
