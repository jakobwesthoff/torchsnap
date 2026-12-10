// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ControlHost` for core's control server: each call asks the main thread
//! and reaches the launcher and the other windows through the registry.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{App, Global};
use serde_json::Value;
use torchsnap_control::handler::ControlError;
use torchsnap_control::host::{BuildInfo, ControlHost, HostInfo, StatusReport, WindowInfo};
use torchsnap_control::snapshot::LauncherSnapshot;
use torchsnap_control::view_trace::Answer as ViewTraceAnswer;

use torchsnap_base::error::Chain;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_platform::{SocketHome, SocketLocation};

use crate::bridge::main_thread::{BridgeError, MainThread};
use crate::shell::registry::{self, LauncherControl};
use crate::shell::spec::{OpenRequest, ShellError, WindowId};
use crate::tray::TrayId;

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
// The view trace follows the channel
// =========================================================

/// The setting that switches the control channel.
const CHANNEL_SETTING: &str = "control_channel.enabled";

/// Keeps the view trace recording exactly while the control channel is
/// on. Nothing reads the trace otherwise, so a stamp site then pays one
/// atomic load.
pub fn follow_channel(notifier: &SettingsNotifier, initial: bool) {
    follow_setting(notifier, initial, crate::view_trace::set_enabled);
}

/// Hands `apply` the value of the channel setting: `initial` now, then
/// each change.
fn follow_setting(
    notifier: &SettingsNotifier,
    initial: bool,
    apply: impl Fn(bool) + Send + 'static,
) {
    apply(initial);
    let mut watch =
        notifier.watch_with_initial::<bool>(CHANNEL_SETTING, serde_json::json!(initial));
    torchsnap_base::runtime::spawn(async move {
        while let Some(enabled) = watch.changed().await {
            apply(enabled);
        }
    });
}

// =========================================================
// Where the socket lives
// =========================================================

/// The control socket of the profile whose app data directory is
/// `data_dir`, with its directory made ready for the server to bind in.
///
/// With `TORCHSNAP_PROFILE_DIR` set, or when the data directory path is
/// too long for a socket address, the socket sits in a short directory
/// below the user's temporary directory, next to the single-instance
/// endpoint. A directory that cannot be made or is refused is logged and
/// the socket falls back to `data_dir`, where the server tries again at
/// its start and says why it cannot bind if the path is too long.
pub fn socket_location(data_dir: &Path) -> SocketLocation {
    #[cfg(target_os = "macos")]
    {
        match torchsnap_platform::macos::single_instance::process_control_socket(data_dir) {
            Ok(location) => location,
            Err(error) => {
                log::error!("control: {}", Chain(&error));
                in_data_dir(data_dir)
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        in_data_dir(data_dir)
    }
}

fn in_data_dir(data_dir: &Path) -> SocketLocation {
    SocketLocation {
        path: data_dir.join("control.sock"),
        home: SocketHome::DataDir,
    }
}

// =========================================================
// The host
// =========================================================

pub struct GpuiControl {
    main_thread: MainThread,
    socket: SocketLocation,
    data_dir: PathBuf,
    tray_id: TrayId,
    commands: ControlCommands,
}

impl GpuiControl {
    pub fn new(
        main_thread: MainThread,
        socket: SocketLocation,
        data_dir: PathBuf,
        tray_id: TrayId,
        commands: ControlCommands,
    ) -> Self {
        Self {
            main_thread,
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
            .ok_or_else(|| ControlError::InvalidState {
                message: "the launcher is not ready yet".into(),
            })
    }

    fn window(&self, name: &str) -> Result<WindowId, ControlError> {
        WindowId::from_name(name).ok_or_else(|| ControlError::InvalidState {
            message: format!("no window is called '{name}'"),
        })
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
        | ShellError::Unavailable { .. }
        | ShellError::Gone { .. }
        | ShellError::NotShown { .. }
        | ShellError::ScreenshotNotWritten { .. } => ControlError::Internal { message },
        ShellError::NotRegistered(_)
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
        self.socket.path.clone()
    }

    fn prepare_socket_dir(&self) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            torchsnap_platform::macos::single_instance::prepare_socket_dir(&self.socket)
                .map_err(|error| std::io::Error::other(Chain(&error).to_string()))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(())
        }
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
                    target_monitor: None,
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

    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
        self.with_launcher(|launcher, cx| (launcher.snapshot)(cx))
    }

    /// The ring is process-wide and behind a lock, so the answer needs no
    /// hop to the main thread.
    fn view_trace(&self, since: Option<u64>) -> Result<ViewTraceAnswer, ControlError> {
        crate::view_trace::read(since)
    }

    fn windows(&self) -> Vec<WindowInfo> {
        self.main_thread
            .ask(registry::list)
            .unwrap_or_else(|error| {
                log::warn!("the window list is not available: {}", Chain(&error));
                Vec::new()
            })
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
