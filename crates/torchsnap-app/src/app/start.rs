// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The start order inside GPUI's run closure. Each step calls a function
//! of the module that owns it. What runs before the run closure (update
//! verify mode, single-instance guard, the application builder) is in
//! `main.rs`.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::App;
use torchsnap_base::error::Chain;
#[expect(
    clippy::disallowed_types,
    reason = "start hands core's handles to the maintenance model, which needs no fake (ADR 0039)"
)]
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
#[expect(
    clippy::disallowed_types,
    reason = "start hands core's handles to the maintenance model, which needs no fake (ADR 0039)"
)]
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;
use torchsnap_platform::{Alert, AlertLevel, Alerts, MainThreadPlatform};
use torchsnap_updates::welcome::WelcomeState;

use crate::adapters;
use crate::app::app_state::{self, AppState};
use crate::app::{dock, install, keymap, platform, single_instance, tray, update};
use crate::bridge::main_thread::{self, MainThread};
use crate::models::{self, shortcuts};
use crate::ports::console::ConsolePort;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::install::InstallPort;
use crate::ports::launcher::LauncherPort;
use crate::ports::settings::SettingsPort;
use crate::ports::shortcuts::ShortcutsPort;
use crate::windows;

/// One method per step of the start, in the order [`run`] calls them.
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
    fn command_line(&mut self, cx: &mut App);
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
    steps.command_line(cx);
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
    welcome: Option<Arc<WelcomeState>>,
    install: Option<Arc<dyn InstallPort>>,
    #[expect(
        clippy::disallowed_types,
        reason = "start hands core's handles to the maintenance model, which needs no fake (ADR 0039)"
    )]
    maintenance: Option<(Arc<FrecencyStore>, Arc<WebsiteMetadataService>)>,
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
        crate::logging::log::init();
        crate::logging::log::attach_file_in_app_logs(crate::adapters::core::APP_IDENTIFIER);
        crate::logging::crash::install_in_log_dir(crate::adapters::core::APP_IDENTIFIER);
    }

    fn main_thread(&mut self, cx: &mut App) {
        main_thread::init(cx);
    }

    fn platform(&mut self, cx: &mut App) {
        platform::init(cx);
        #[cfg(target_os = "linux")]
        platform::load_emoji_font(cx);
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
                self.maintenance = Some((core.frecency, core.website_metadata));
                cx.global_mut::<AppState>().on_quit = Some(core.shutdown);
                app_state::install_quit_hook(cx);
                true
            }
            Err(error) => {
                log::error!(reason:% = format_args!("{error:#}"); "Could not start the core: {error:#}");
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
        let log_file = crate::logging::log::app_log_file(crate::adapters::core::APP_IDENTIFIER);
        let alert = failed_start_alert(
            &line,
            log_file.as_deref(),
            torchsnap_base::app_dirs::AppDirs::resolve(crate::adapters::core::APP_IDENTIFIER)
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
        if let Some(state) = self.welcome.take() {
            windows::welcome::lifecycle::init(state, cx);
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
        if let Some((frecency, metadata)) = self.maintenance.take() {
            models::maintenance::init(frecency, metadata, cx);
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
        windows::welcome::lifecycle::maybe_open(cx);
    }

    fn command_line(&mut self, cx: &mut App) {
        single_instance::start(cx);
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
                log::warn!(reason:% = Chain(&error); "Could not show the start failure: {}", Chain(&error));
                flush();
            }
        }
        None => {
            log::warn!("Could not show the start failure: there is no alert service");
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
#[path = "start_tests.rs"]
mod tests;
