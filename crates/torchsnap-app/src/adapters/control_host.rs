// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ControlHost` for core's control server: each call asks the main thread
//! and reaches the launcher and the other windows through the registry.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{App, Global};
use serde_json::Value;
use torchsnap_control::handler::ControlError;
use torchsnap_control::host::{
    BuildInfo, ControlHost, EntryTarget, HostInfo, RunReport, StatusReport, WindowInfo,
};
use torchsnap_control::snapshot::LauncherSnapshot;
use torchsnap_control::view_trace::Answer as ViewTraceAnswer;

use torchsnap_base::error::Chain;
use torchsnap_base::settings::keys::{ControlChannelEnabled, ControlChannelViewTrace, SettingKey};
use torchsnap_base::settings::notifier::SettingsNotifier;

use crate::app::tray::TrayId;
use crate::bridge::main_thread::{BridgeError, MainThread};
use crate::shell::registry::{self, LauncherControl};
use crate::shell::spec::{OpenRequest, ShellError, WindowId};

// =========================================================
// Commands registered by other models
// =========================================================

/// A control method that lives with the model that answers it, such as
/// the update commands. It runs on the main thread.
pub type Command = Arc<dyn Fn(Value, &mut App) -> Result<Value, ControlError> + Send + Sync>;

/// The methods models added to the control channel, by name. The server
/// is built in the core step of the start, before the models exist, so
/// they register afterwards and the host looks the method up per call.
#[derive(Clone, Default)]
pub struct ControlCommands(Arc<Mutex<BTreeMap<String, Command>>>);

impl Global for ControlCommands {}

impl ControlCommands {
    fn get(&self, method: &str) -> Option<Command> {
        self.0.lock().expect("not poisoned").get(method).cloned()
    }
}

/// The registry of added control methods; created by the first call.
pub fn commands(cx: &mut App) -> ControlCommands {
    cx.default_global::<ControlCommands>().clone()
}

/// Adds the control method `method`. A built-in method of the same name
/// wins, so an added method cannot replace `show` or `window.open`.
pub fn register_command(
    method: &str,
    command: impl Fn(Value, &mut App) -> Result<Value, ControlError> + Send + Sync + 'static,
    cx: &mut App,
) {
    commands(cx)
        .0
        .lock()
        .expect("not poisoned")
        .insert(method.to_owned(), Arc::new(command));
}

// =========================================================
// The view trace follows its two switches
// =========================================================

const CHANNEL_SETTING: &str = ControlChannelEnabled::KEY;
const TRACE_SETTING: &str = ControlChannelViewTrace::KEY;

/// The two settings the view trace records under.
#[derive(Debug, Clone, Copy)]
pub struct Switches {
    /// The control socket listens.
    pub channel: bool,
    /// The View trace switch on the Developer page.
    pub trace: bool,
}

impl Switches {
    fn recording(self) -> bool {
        self.channel && self.trace
    }
}

/// The message of `view.trace` while the trace does not record. The
/// server answers only while the channel is on, so it is the View trace
/// switch that is off.
const TRACE_OFF: &str = "the view trace is off; turn on View trace under Settings > Developer";

/// Keeps the view trace recording exactly while both switches are on,
/// from `initial` on. A stamp site otherwise pays one atomic load.
pub fn follow_switches(notifier: &SettingsNotifier, initial: Switches) {
    follow_settings(notifier, initial, crate::logging::view_trace::set_enabled);
}

/// Hands `apply` whether the trace records: for `initial` now, then after
/// each change of either switch.
fn follow_settings(
    notifier: &SettingsNotifier,
    initial: Switches,
    apply: impl Fn(bool) + Send + 'static,
) {
    apply(initial.recording());
    // Each setting has its own watch and task. Both change the switches
    // and apply the result under one lock, so the state applied last is
    // the one both switches are in.
    let shared = Arc::new(Mutex::new((initial, apply)));
    watch_switch(
        notifier,
        CHANNEL_SETTING,
        initial.channel,
        &shared,
        |switches, on| {
            switches.channel = on;
        },
    );
    watch_switch(
        notifier,
        TRACE_SETTING,
        initial.trace,
        &shared,
        |switches, on| {
            switches.trace = on;
        },
    );
}

fn watch_switch<A: Fn(bool) + Send + 'static>(
    notifier: &SettingsNotifier,
    key: &str,
    initial: bool,
    shared: &Arc<Mutex<(Switches, A)>>,
    set: fn(&mut Switches, bool),
) {
    let mut watch = notifier.watch_with_initial::<bool>(key, serde_json::json!(initial));
    let shared = Arc::clone(shared);
    torchsnap_base::runtime::spawn(async move {
        while let Some(on) = watch.changed().await {
            let mut guard = shared
                .lock()
                .expect("no code panics while it holds the switches");
            let (switches, apply) = &mut *guard;
            set(switches, on);
            apply(switches.recording());
        }
    });
}

// =========================================================
// The host
// =========================================================

/// How long `run` waits for the launcher's answer. The launcher waits up to 15
/// seconds for an action and then says so (ADR 107), which this lets through.
const RUN_TIMEOUT: Duration = Duration::from_secs(20);

pub struct GpuiControl {
    main_thread: MainThread,
    /// [`RUN_TIMEOUT`], which a test shortens.
    run_timeout: Duration,
    socket: PathBuf,
    data_dir: PathBuf,
    tray_id: TrayId,
    commands: ControlCommands,
}

impl GpuiControl {
    pub fn new(
        main_thread: MainThread,
        socket: PathBuf,
        data_dir: PathBuf,
        tray_id: TrayId,
        commands: ControlCommands,
    ) -> Self {
        Self {
            main_thread,
            run_timeout: RUN_TIMEOUT,
            socket,
            data_dir,
            tray_id,
            commands,
        }
    }

    fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut App) -> T + Send + 'static,
    ) -> Result<T, ControlError> {
        self.main_thread.ask(f).map_err(control_error)
    }

    /// Runs `f` with the launcher's controls on the main thread. They
    /// exist once the launcher window is registered, a few steps after the
    /// server starts.
    fn with_launcher<T: Send + 'static>(
        &self,
        f: impl FnOnce(LauncherControl, &mut App) -> T + Send + 'static,
    ) -> Result<T, ControlError> {
        self.ask(move |cx| registry::launcher_control(cx).map(|launcher| f(launcher, cx)))?
            .ok_or_else(launcher_not_ready)
    }

    fn window(&self, name: &str) -> Result<WindowId, ControlError> {
        WindowId::from_name(name).ok_or_else(|| ControlError::InvalidState {
            message: format!("no window is called '{name}'"),
        })
    }
}

fn launcher_not_ready() -> ControlError {
    ControlError::InvalidState {
        message: "the launcher is not ready yet".into(),
    }
}

fn control_error(error: BridgeError) -> ControlError {
    match error {
        BridgeError::TimedOut => ControlError::Unanswered {
            message: "the launcher did not answer in time".into(),
        },
        BridgeError::ShuttingDown
        | BridgeError::OnMainThread
        | BridgeError::TaskFailed
        | BridgeError::PoolFull => ControlError::Internal {
            message: error.to_string(),
        },
    }
}

fn shell_error(error: &ShellError) -> ControlError {
    let message = Chain(error).to_string();
    match error {
        ShellError::OpenFailed { .. }
        | ShellError::Gone { .. }
        | ShellError::NotShown { .. }
        | ShellError::ScreenshotNotWritten { .. } => ControlError::Internal { message },
        // A window whose setting is off answers like any call that needs
        // a setting turned on, such as `view.trace`.
        ShellError::Unavailable { .. }
        | ShellError::NotRegistered(_)
        | ShellError::WrongRequest(_)
        | ShellError::NotOpen(_)
        | ShellError::NoRenderer => ControlError::InvalidState { message },
    }
}

/// The request that opens `id` with the `params` of `window.open`. Only
/// the settings window takes any: `{"section": "<id>"}`.
fn open_request(id: WindowId, params: Option<&Value>) -> Result<OpenRequest, ControlError> {
    Ok(match id {
        WindowId::Launcher => OpenRequest::Launcher,
        WindowId::Console => OpenRequest::Console,
        WindowId::Update => OpenRequest::Update,
        WindowId::Welcome => OpenRequest::Welcome,
        WindowId::Settings => {
            let section = match params.and_then(|params| params.get("section")) {
                None | Some(Value::Null) => None,
                Some(Value::String(section)) => Some(section.clone()),
                Some(other) => {
                    return Err(ControlError::InvalidState {
                        message: format!("'section' must be a string, got {other}"),
                    });
                }
            };
            OpenRequest::Settings { section }
        }
    })
}

impl ControlHost for GpuiControl {
    fn socket_path(&self) -> PathBuf {
        self.socket.clone()
    }

    /// Before the launcher is registered the app is running but not
    /// ready, which is an answer a harness polls for, not an error.
    fn status(&self) -> Result<StatusReport, ControlError> {
        self.ask(|cx| {
            registry::launcher_control(cx).map_or(
                StatusReport {
                    visible: false,
                    focused: false,
                    ready: false,
                },
                |launcher| (launcher.status)(cx),
            )
        })
    }

    fn shown_count(&self) -> Option<u64> {
        self.ask(|cx| registry::shown_count(WindowId::Launcher, cx))
            .ok()
    }

    fn show(&self) -> Result<(), ControlError> {
        self.ask(registry::show_launcher_when_ready)
    }

    fn hide(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.hide)(cx))
    }

    fn toggle(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.toggle)(cx))
    }

    fn dismiss(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.dismiss)(cx))
    }

    fn set_query(&self, text: &str) -> Result<(), ControlError> {
        let text = text.to_owned();
        self.with_launcher(move |launcher, cx| (launcher.set_query)(text, cx))
    }

    fn press_key(&self, chord: &str) -> Result<(), ControlError> {
        let key = chord.to_owned();
        self.with_launcher(move |launcher, cx| (launcher.press_key)(&key, cx))
            .flatten()
            .map_err(|error| error.could_not(&format!("press '{chord}'")))
    }

    fn select(&self, target: &EntryTarget) -> Result<(), ControlError> {
        let target = target.clone();
        self.with_launcher(move |launcher, cx| (launcher.select)(&target, cx))
            .flatten()
            .map_err(|error| error.could_not("select the entry"))
    }

    fn run(&self, target: &EntryTarget, slot: &str) -> Result<RunReport, ControlError> {
        let (target, slot) = (target.clone(), slot.to_owned());
        // The action goes on when this wait ends before it, and its answer
        // then finds nobody.
        let answer = self
            .main_thread
            .ask_deferred_within(self.run_timeout, move |cx, reply| {
                let Some(launcher) = registry::launcher_control(cx) else {
                    reply.send(Err(launcher_not_ready()));
                    return;
                };
                let run = (launcher.run)(&target, &slot, cx);
                cx.spawn(async move |_| reply.send(run.await)).detach();
            });
        match answer {
            Ok(outcome) => outcome.map_err(|error| error.could_not("run the entry")),
            // The wait can end before the action or before the launcher got
            // to it, so the message doesn't say that nothing ran.
            Err(BridgeError::TimedOut) => Err(ControlError::Unanswered {
                message: "Could not learn what became of the action: it did not end in time".into(),
            }),
            Err(error) => Err(control_error(error).could_not("run the entry")),
        }
    }

    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
        self.with_launcher(|launcher, cx| (launcher.snapshot)(cx))
    }

    /// The ring is process-wide and behind a lock, so the answer needs no
    /// hop to the main thread.
    fn view_trace(&self, since: Option<u64>) -> Result<ViewTraceAnswer, ControlError> {
        if !crate::logging::view_trace::is_enabled() {
            return Err(ControlError::InvalidState {
                message: TRACE_OFF.to_owned(),
            });
        }
        crate::logging::view_trace::read(since)
    }

    fn windows(&self) -> Result<Vec<WindowInfo>, ControlError> {
        self.ask(registry::list)
    }

    fn window_open(&self, id: &str, params: Option<&Value>) -> Result<(), ControlError> {
        let request = open_request(self.window(id)?, params)?;
        // The answer waits for the window to be shown, so a client can use
        // the window as soon as `window.open` returns.
        self.main_thread
            .ask_deferred(move |cx, reply| {
                registry::open_then(
                    request,
                    move |outcome, _| reply.send(outcome.as_ref().map(|_| ()).map_err(shell_error)),
                    cx,
                );
            })
            .map_err(control_error)?
    }

    fn window_close(&self, id: &str) -> Result<bool, ControlError> {
        let id = self.window(id)?;
        self.ask(move |cx| registry::close(id, cx))
    }

    fn window_snapshot(&self, id: &str) -> Result<Value, ControlError> {
        let id = self.window(id)?;
        self.ask(move |cx| registry::snapshot(id, cx))?
            .map_err(|error| shell_error(&error))
    }

    fn window_screenshot(&self, id: &str, path: &Path) -> Result<(), ControlError> {
        let id = self.window(id)?;
        let path = path.to_owned();
        // The answer waits for a fade-in that is still running, so the
        // picture shows the window as it settles.
        self.main_thread
            .ask_deferred(move |cx, reply| {
                registry::screenshot_then(
                    id,
                    path,
                    move |outcome, _| reply.send(outcome.map_err(|error| shell_error(&error))),
                    cx,
                );
            })
            .map_err(control_error)?
    }

    fn command(&self, method: &str, params: &Value) -> Option<Result<Value, ControlError>> {
        let command = self.commands.get(method)?;
        let params = params.clone();
        Some(
            self.ask(move |cx| command(params, cx))
                .and_then(|answer| answer),
        )
    }

    fn info(&self) -> Result<HostInfo, ControlError> {
        Ok(HostInfo {
            build: BuildInfo {
                version: env!("CARGO_PKG_VERSION"),
                git_hash: env!("TORCHSNAP_GIT_HASH"),
            },
            data_dir: self.data_dir.clone(),
            tray_id: self.tray_id.get(),
            display: None,
        })
    }
}

#[cfg(test)]
#[path = "control_host_tests.rs"]
mod tests;
