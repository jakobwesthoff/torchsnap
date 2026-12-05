// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The start order inside GPUI's run closure (architecture section 5.6,
//! steps 6 to 22). Each step calls one owner function; an owner fills its
//! function and touches no other step. The steps before the run closure
//! (update verify mode, single-instance guard, the application builder)
//! are in `main.rs`.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::App;
use torchsnap_core::error::Chain;
use torchsnap_platform::{Alert, AlertLevel, Alerts, MainThreadPlatform};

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
use crate::{dock, install, keymap, models, platform, shortcuts, tray, update, welcome, windows};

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
    /// Called once when `core` returned `false`, before [`run`] returns.
    /// The app cannot go on: this step ends the process.
    fn start_failed(&mut self, cx: &mut App);
    fn models(&mut self, cx: &mut App);
    fn windows(&mut self, cx: &mut App);
    fn feature_models(&mut self, cx: &mut App);
    fn keymap(&mut self, cx: &mut App);
    fn tray(&mut self, cx: &mut App);
    fn dock(&mut self, cx: &mut App);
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
        steps.start_failed(cx);
        return false;
    }
    steps.models(cx);
    steps.windows(cx);
    steps.feature_models(cx);
    steps.keymap(cx);
    steps.tray(cx);
    steps.dock(cx);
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
    /// Why the core did not start, as one line.
    failure: Option<String>,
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
        platform::read_system_reduce_motion(cx);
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
                self.failure = Some(failure_line(&error));
                false
            }
        }
    }

    fn start_failed(&mut self, cx: &mut App) {
        let line = self
            .failure
            .take()
            .unwrap_or_else(|| "the core did not start".to_owned());
        let log_file = crate::log::app_log_file(crate::adapters::core::APP_IDENTIFIER);
        let alert = failed_start_alert(
            &line,
            log_file.as_deref(),
            torchsnap_core::app_dirs::AppDirs::resolve(crate::adapters::core::APP_IDENTIFIER)
                .ok()
                .map(|dirs| dirs.home_dir)
                .as_deref(),
        );
        spawn_failed_start_report(
            alert,
            || log::logger().flush(),
            || std::process::exit(1),
            cx,
        );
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

    fn dock(&mut self, cx: &mut App) {
        dock::init(cx);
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

// =========================================================
// A start that cannot go on
// =========================================================

/// The error and every cause behind it on one line, such as
/// `open the settings store: parse ...: expected value`.
fn failure_line(error: &anyhow::Error) -> String {
    format!("{error:#}")
}

/// What the user is told when the app cannot start. `log_file` is where a
/// release build keeps its log; `home` shortens that path to `~/...`.
fn failed_start_alert(line: &str, log_file: Option<&Path>, home: Option<&Path>) -> Alert {
    let message = match log_file {
        Some(file) => {
            let shown = home
                .and_then(|home| file.strip_prefix(home).ok())
                .map_or_else(
                    || file.display().to_string(),
                    |rest| format!("~/{}", rest.display()),
                );
            format!("{line}. Details are in {shown}.")
        }
        None => format!("{line}."),
    };
    Alert {
        level: AlertLevel::Error,
        title: "Torchsnap could not start".to_owned(),
        message,
        button: "Quit".to_owned(),
    }
}

/// Writes the log, tells the user, and ends the process, in this order.
/// The log goes first because the alert waits for a click and the line
/// that explains the failure may still sit in the log writer's queue.
/// Without an alert service, or when it refuses, the process still ends.
fn report_failed_start(
    alert: &Alert,
    flush: impl Fn(),
    alerts: Option<Rc<dyn Alerts>>,
    exit: impl FnOnce(),
) {
    flush();
    match alerts {
        Some(alerts) => {
            if let Err(error) = alerts.show(alert) {
                log::warn!("the start failure could not be shown: {}", Chain(&error));
                flush();
            }
        }
        None => {
            log::warn!("the start failure could not be shown: no alert service");
            flush();
        }
    }
    exit();
}

/// Runs [`report_failed_start`] as a foreground task. The alert runs a
/// nested event loop, and while the start closure runs the `App` is
/// borrowed: another event handler that reaches for it meanwhile would
/// panic, so the report waits until the closure has returned.
fn spawn_failed_start_report(
    alert: Alert,
    flush: impl Fn() + 'static,
    exit: impl FnOnce() + 'static,
    cx: &mut App,
) {
    let alerts = MainThreadPlatform::current().map(|platform| platform.alerts);
    cx.spawn(async move |_| report_failed_start(&alert, flush, alerts, exit))
        .detach();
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
        fn start_failed(&mut self, _: &mut App) {
            self.steps.push("start_failed");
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
        fn dock(&mut self, _: &mut App) {
            self.steps.push("dock");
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
                "dock",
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
        assert_eq!(steps.steps.last(), Some(&"start_failed"));
        assert_eq!(
            steps
                .steps
                .iter()
                .filter(|step| **step == "start_failed")
                .count(),
            1
        );
        assert_eq!(steps.steps[steps.steps.len() - 2], "core");
    }

    use std::cell::RefCell;

    use torchsnap_platform::fake::Fake;

    /// Records the order of what a failed start does.
    fn recorded() -> Rc<RefCell<Vec<&'static str>>> {
        Rc::new(RefCell::new(Vec::new()))
    }

    fn alert() -> Alert {
        failed_start_alert("open the settings store: disk full", None, None)
    }

    /// An alert service that writes into the order record.
    struct Probe {
        events: Rc<RefCell<Vec<&'static str>>>,
        refuse: bool,
    }

    impl Alerts for Probe {
        fn show(&self, _: &Alert) -> torchsnap_platform::PlatformResult<()> {
            self.events.borrow_mut().push("alert");
            if self.refuse {
                return Err(torchsnap_platform::PlatformError::Unsupported {
                    operation: "Alerts::show",
                });
            }
            Ok(())
        }
    }

    fn reported(refuse: bool) -> Vec<&'static str> {
        let events = recorded();
        let (on_flush, on_exit) = (events.clone(), events.clone());
        let alerts: Rc<dyn Alerts> = Rc::new(Probe {
            events: events.clone(),
            refuse,
        });

        report_failed_start(
            &alert(),
            move || on_flush.borrow_mut().push("flush"),
            Some(alerts),
            move || on_exit.borrow_mut().push("exit"),
        );

        events.borrow().clone()
    }

    #[test]
    fn the_log_is_flushed_before_the_alert_and_the_process_ends_last() {
        assert_eq!(reported(false), ["flush", "alert", "exit"]);
    }

    #[test]
    fn a_refused_alert_is_logged_and_the_process_still_ends() {
        assert_eq!(reported(true), ["flush", "alert", "flush", "exit"]);
    }

    #[test]
    fn without_an_alert_service_the_log_is_flushed_and_the_process_ends() {
        let events = recorded();
        let (on_flush, on_exit) = (events.clone(), events.clone());

        report_failed_start(
            &alert(),
            move || on_flush.borrow_mut().push("flush"),
            None,
            move || on_exit.borrow_mut().push("exit"),
        );

        assert_eq!(*events.borrow(), ["flush", "flush", "exit"]);
    }

    #[test]
    fn the_alert_names_the_failure_and_the_log_file_of_a_release_build() {
        let log = Path::new("/Users/ada/Library/Logs/Torchsnap/torchsnap.log");

        let alert = failed_start_alert(
            "open the settings store: disk full",
            Some(log),
            Some(Path::new("/Users/ada")),
        );

        assert_eq!(alert.title, "Torchsnap could not start");
        assert_eq!(
            alert.message,
            "open the settings store: disk full. Details are in ~/Library/Logs/Torchsnap/torchsnap.log."
        );
        assert_eq!(alert.button, "Quit");
        assert_eq!(alert.level, AlertLevel::Error);
    }

    #[test]
    fn a_log_file_outside_the_home_directory_is_shown_in_full_and_a_debug_build_names_none() {
        let outside = failed_start_alert(
            "x",
            Some(Path::new("/var/log/t.log")),
            Some(Path::new("/Users/ada")),
        );
        assert_eq!(outside.message, "x. Details are in /var/log/t.log.");

        assert_eq!(failed_start_alert("x", None, None).message, "x.");
    }

    #[test]
    fn the_failure_line_carries_every_cause_of_a_two_level_error() {
        let error = anyhow::Error::new(std::io::Error::other("disk full"))
            .context("open the settings store");

        assert_eq!(failure_line(&error), "open the settings store: disk full");
    }

    #[gpui::test]
    fn the_report_runs_after_the_start_closure_has_returned(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.main_thread().install();
        let exited = Rc::new(std::cell::Cell::new(false));
        let on_exit = exited.clone();

        cx.update(|cx| {
            spawn_failed_start_report(alert(), || {}, move || on_exit.set(true), cx);
            // Still inside the closure: nothing was shown, nothing ended.
            assert!(fake.state().alerts.is_empty());
            assert!(!exited.get());
        });
        cx.run_until_parked();

        assert_eq!(fake.state().alerts, [alert()]);
        assert!(exited.get());
    }
}
