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
use torchsnap_core::control::handler::ControlError;
use torchsnap_core::control::host::{BuildInfo, ControlHost, HostInfo, StatusReport, WindowInfo};
use torchsnap_core::control::snapshot::LauncherSnapshot;

use torchsnap_core::error::Chain;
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
        BridgeError::Timeout => ControlError::Unanswered {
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

fn shell_error(error: ShellError) -> ControlError {
    let message = Chain(&error).to_string();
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
        self.ask(move |cx| registry::open(request, cx))?
            .map_err(shell_error)
    }

    fn window_close(&self, id: &str) -> Result<bool, ControlError> {
        let id = self.window(id)?;
        self.ask(move |cx| registry::close(id, cx))
    }

    fn window_snapshot(&self, id: &str) -> Result<Value, ControlError> {
        let id = self.window(id)?;
        self.ask(move |cx| registry::snapshot(id, cx))?
            .map_err(shell_error)
    }

    fn window_screenshot(&self, id: &str, path: &Path) -> Result<(), ControlError> {
        let id = self.window(id)?;
        let path = path.to_owned();
        self.ask(move |cx| registry::screenshot(id, &path, cx))?
            .map_err(shell_error)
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
mod tests {
    use gpui::{Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div};
    use serde_json::json;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::bridge::main_thread::Recorder;
    use crate::shell::spec::{Presentation, WindowSpec};
    use crate::tray::tray_id;

    /// A settings window stand-in that reports the section it was given.
    struct Win {
        section: Option<String>,
    }

    impl Render for Win {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl WindowSpec for Win {
        const ID: WindowId = WindowId::Settings;
        const PRESENTATION: Presentation = Presentation::Activate;
        type Params = Option<String>;

        fn params(request: OpenRequest) -> Option<Self::Params> {
            match request {
                OpenRequest::Settings { section } => Some(section),
                _ => None,
            }
        }
        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }
        fn build(section: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
            Self { section }
        }
        fn reopen(&mut self, section: Self::Params, _: &mut Window, _: &mut Context<Self>) {
            self.section = section;
        }
        fn snapshot(&self, _: &App) -> Value {
            json!({ "section": self.section })
        }
    }

    /// A stand-in for a window without parameters: it registers under `$id`
    /// and opens for the requests matching `$request`.
    macro_rules! plain_window {
        ($name:ident, $id:expr, $request:pat) => {
            struct $name;

            impl Render for $name {
                fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                    div()
                }
            }

            impl WindowSpec for $name {
                const ID: WindowId = $id;
                const PRESENTATION: Presentation = Presentation::Activate;
                type Params = ();

                fn params(request: OpenRequest) -> Option<()> {
                    matches!(request, $request).then_some(())
                }
                fn options(_: &(), _: &App) -> WindowOptions {
                    WindowOptions::default()
                }
                fn build(_: (), _: &mut Window, _: &mut Context<Self>) -> Self {
                    Self
                }
                fn reopen(&mut self, _: (), _: &mut Window, _: &mut Context<Self>) {}
                fn snapshot(&self, _: &App) -> Value {
                    Value::Null
                }
            }
        };
    }

    plain_window!(Shown, WindowId::Launcher, OpenRequest::Launcher);
    plain_window!(Dev, WindowId::Console, OpenRequest::Console);

    #[derive(Default)]
    struct ShowCount(usize);

    impl Global for ShowCount {}

    fn counting_launcher() -> LauncherControl {
        LauncherControl {
            show: |cx| cx.default_global::<ShowCount>().0 += 1,
            hide: |_| {},
            toggle: |_| {},
            dismiss: |_| {},
            set_query: |_, _| {},
            status: |_| unreachable!("a show reads no status"),
            snapshot: |_| unreachable!("a show takes no snapshot"),
        }
    }

    struct Rig {
        control: Arc<GpuiControl>,
        recorder: Recorder,
        tray_id: TrayId,
        _fake: Fake,
    }

    fn rig(cx: &mut TestAppContext) -> Rig {
        rig_at(
            cx,
            SocketLocation {
                path: PathBuf::from("/tmp/control.sock"),
                home: SocketHome::DataDir,
            },
        )
    }

    fn rig_at(cx: &mut TestAppContext, socket: SocketLocation) -> Rig {
        let fake = Fake::new();
        fake.main_thread().install();
        let (main_thread, recorder) = MainThread::recording();
        let (control, tray_id) = cx.update(|cx| {
            let tray_id = tray_id(cx);
            let control = GpuiControl::new(
                main_thread,
                socket,
                PathBuf::from("/data"),
                tray_id.clone(),
                commands(cx),
            );
            (control, tray_id)
        });
        Rig {
            control: Arc::new(control),
            recorder,
            tray_id,
            _fake: fake,
        }
    }

    /// Calls `call` on another thread, as the control server does, and
    /// answers its asks on this one until it returns.
    fn serve<T: Send + 'static>(
        rig: &mut Rig,
        cx: &mut TestAppContext,
        call: impl FnOnce(&GpuiControl) -> T + Send + 'static,
    ) -> T {
        let control = rig.control.clone();
        let caller = std::thread::spawn(move || call(&control));
        while !caller.is_finished() {
            cx.update(|cx| rig.recorder.run_pending(cx));
            cx.run_until_parked();
            std::thread::yield_now();
        }
        caller.join().expect("the caller did not panic")
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn the_host_makes_its_socket_directory_private_again_through_the_platform(
        cx: &mut TestAppContext,
    ) {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir_in("/tmp").expect("a temp dir");
        let short = dir.path().join("ts-00000000");
        let rig = rig_at(
            cx,
            SocketLocation {
                path: short.join("control.sock"),
                home: SocketHome::SharedTmp,
            },
        );

        rig.control
            .prepare_socket_dir()
            .expect("the host creates the missing directory");

        let mode = std::fs::metadata(&short)
            .expect("the directory exists")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn the_host_reports_a_refused_socket_directory(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir_in("/tmp").expect("a temp dir");
        let target = dir.path().join("target");
        std::fs::create_dir(&target).expect("creates");
        let link = dir.path().join("ts-link");
        std::os::unix::fs::symlink(&target, &link).expect("links");
        let rig = rig_at(
            cx,
            SocketLocation {
                path: link.join("control.sock"),
                home: SocketHome::SharedTmp,
            },
        );

        let error = rig
            .control
            .prepare_socket_dir()
            .expect_err("a link is refused");

        assert!(error.to_string().contains("symbolic link"), "{error}");
    }

    #[gpui::test]
    fn info_has_no_tray_id_before_the_tray_is_shown(cx: &mut TestAppContext) {
        let rig = rig(cx);
        assert_eq!(rig.control.info().expect("info answers").tray_id, None);
    }

    #[gpui::test]
    fn info_reports_the_id_of_the_shown_tray(cx: &mut TestAppContext) {
        let rig = rig(cx);
        rig.tray_id.set(Some("tray-7".into()));
        assert_eq!(
            rig.control.info().expect("info answers").tray_id.as_deref(),
            Some("tray-7")
        );
    }

    #[gpui::test]
    fn info_carries_the_git_hash_of_the_build(cx: &mut TestAppContext) {
        let info = rig(cx).control.info().expect("info answers");
        assert!(!info.build.git_hash.is_empty());
        assert_ne!(info.build.git_hash, "gpui", "the placeholder is gone");
        assert_eq!(info.build.version, env!("CARGO_PKG_VERSION"));
    }

    // ---- readiness ----

    #[gpui::test]
    fn status_before_the_launcher_is_registered_says_not_ready(cx: &mut TestAppContext) {
        let mut rig = rig(cx);

        let status = serve(&mut rig, cx, |control| control.status().expect("answers"));

        assert!(!status.ready);
        assert!(!status.visible);
    }

    #[gpui::test]
    fn the_launcher_methods_before_registration_fail_with_a_state_error(cx: &mut TestAppContext) {
        let mut rig = rig(cx);

        let errors = serve(&mut rig, cx, |control| {
            [
                control.hide().expect_err("not ready"),
                control.toggle().expect_err("not ready"),
                control.dismiss().expect_err("not ready"),
                control.set_query("x").expect_err("not ready"),
                control.snapshot().expect_err("not ready"),
            ]
        });

        for error in errors {
            assert_eq!(error.code(), -1);
            assert!(error.message().contains("not ready"), "{}", error.message());
        }
    }

    #[gpui::test]
    fn a_show_before_registration_is_answered_and_runs_once_the_launcher_registers(
        cx: &mut TestAppContext,
    ) {
        let mut rig = rig(cx);

        serve(&mut rig, cx, |control| {
            control.show().expect("a show queues instead of failing");
        });
        cx.update(|cx| {
            assert_eq!(cx.default_global::<ShowCount>().0, 0, "nothing to show yet");
            registry::register_launcher_control(counting_launcher(), cx);
            assert_eq!(cx.default_global::<ShowCount>().0, 1, "the queued show ran");
        });
    }

    #[gpui::test]
    fn several_shows_before_registration_run_one_show(cx: &mut TestAppContext) {
        let mut rig = rig(cx);

        serve(&mut rig, cx, |control| {
            control.show().expect("queues");
            control.show().expect("queues");
        });
        cx.update(|cx| {
            registry::register_launcher_control(counting_launcher(), cx);
            assert_eq!(cx.default_global::<ShowCount>().0, 1);
        });
    }

    #[gpui::test]
    fn a_show_after_registration_shows_at_once_and_queues_nothing(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(|cx| registry::register_launcher_control(counting_launcher(), cx));

        serve(&mut rig, cx, |control| control.show().expect("shows"));
        assert_eq!(cx.update(|cx| cx.default_global::<ShowCount>().0), 1);

        cx.update(|cx| registry::register_launcher_control(counting_launcher(), cx));
        assert_eq!(
            cx.update(|cx| cx.default_global::<ShowCount>().0),
            1,
            "registering again does not replay the show"
        );
    }

    #[gpui::test]
    fn status_after_registration_is_the_launchers(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(|cx| {
            registry::register_launcher_control(
                LauncherControl {
                    show: |_| {},
                    hide: |_| {},
                    toggle: |_| {},
                    dismiss: |_| {},
                    set_query: |_, _| {},
                    status: |_| StatusReport {
                        visible: true,
                        focused: false,
                        ready: true,
                        target_monitor: None,
                    },
                    snapshot: |_| unreachable!("status takes no snapshot"),
                },
                cx,
            );
        });

        let status = serve(&mut rig, cx, |control| control.status().expect("answers"));

        assert!(status.ready && status.visible);
    }

    // ---- shown count ----

    #[gpui::test]
    fn the_shown_count_follows_the_launcher_window_being_shown(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        assert_eq!(
            serve(&mut rig, cx, |control| control.shown_count()),
            Some(0)
        );
        // The launcher's own window type is not under test; any window
        // registered under its id is counted the same way.
        cx.update(|cx| {
            registry::register::<Shown>(cx);
            registry::open(OpenRequest::Launcher, cx).expect("opens");
            registry::close(WindowId::Launcher, cx);
            registry::open(OpenRequest::Launcher, cx).expect("opens again");
        });

        assert_eq!(
            serve(&mut rig, cx, |control| control.shown_count()),
            Some(2)
        );
    }

    // ---- window commands ----

    #[gpui::test]
    fn window_open_with_a_section_reaches_the_window_and_its_snapshot(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(registry::register::<Win>);

        let snapshot = serve(&mut rig, cx, |control| {
            control
                .window_open("settings", Some(&json!({"section": "gadgets"})))
                .expect("opens");
            control.window_snapshot("settings").expect("snapshot")
        });

        assert_eq!(snapshot, json!({"section": "gadgets"}));
    }

    #[gpui::test]
    fn a_window_list_that_cannot_be_asked_for_is_empty_and_logged(cx: &mut TestAppContext) {
        let rig = rig(cx);
        rig.control.main_thread.begin_closing();

        // The test's own thread is the queue's foreground, which refuses to
        // ask itself; the control server asks from another thread, and the
        // capture follows it there because it is thread-local.
        let records = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    crate::test_support::log_capture::logged_during(|| {
                        assert!(rig.control.windows().is_empty());
                    })
                })
                .join()
                .expect("the caller did not panic")
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, log::Level::Warn);
        assert!(
            records[0].message.ends_with("the app is shutting down"),
            "{}",
            records[0].message
        );
    }

    /// The entry of `label` in a `windows` answer.
    fn entry<'a>(windows: &'a [WindowInfo], label: &str) -> &'a WindowInfo {
        windows
            .iter()
            .find(|window| window.label == label)
            .unwrap_or_else(|| panic!("no entry for '{label}' in {windows:?}"))
    }

    #[gpui::test]
    fn windows_lists_every_kind_and_marks_the_open_one(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(registry::register::<Win>);

        let mut windows = serve(&mut rig, cx, |control| {
            control.window_open("settings", None).expect("opens");
            control.windows()
        });

        // The order is the `windows` handler's business; the host lists
        // each kind once, under the label the API documents.
        windows.sort_by(|a, b| a.label.cmp(&b.label));
        assert_eq!(
            windows.iter().map(|w| w.label.as_str()).collect::<Vec<_>>(),
            ["devtools", "main", "settings", "update", "welcome"]
        );
        assert_eq!(
            windows
                .iter()
                .filter(|w| w.open)
                .map(|w| w.label.as_str())
                .collect::<Vec<_>>(),
            ["settings"]
        );
    }

    #[gpui::test]
    fn every_open_window_is_marked_open(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(|cx| {
            registry::register::<Win>(cx);
            registry::register::<Shown>(cx);
            registry::register::<Dev>(cx);
        });

        let windows = serve(&mut rig, cx, |control| {
            control.window_open("settings", None).expect("opens");
            control.window_open("main", None).expect("opens");
            control.window_open("devtools", None).expect("opens");
            control.windows()
        });

        for label in ["settings", "main", "devtools"] {
            assert!(entry(&windows, label).open, "{label}");
        }
        for label in ["update", "welcome"] {
            assert!(!entry(&windows, label).open, "{label}");
        }
    }

    #[gpui::test]
    fn a_closed_window_keeps_its_title_and_is_not_focused(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(registry::register::<Win>);

        let windows = serve(&mut rig, cx, |control| {
            control.window_open("settings", None).expect("opens");
            control.window_close("settings").expect("answers");
            control.windows()
        });

        let settings = entry(&windows, "settings");
        assert!(!settings.open);
        assert!(!settings.focused);
        assert_eq!(settings.title, "Torchsnap Settings");
        assert_eq!(entry(&windows, "update").title, "Software Update");
        assert_eq!(entry(&windows, "welcome").title, "Welcome to Torchsnap");
    }

    #[gpui::test]
    fn window_close_reports_and_removes_the_window(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(registry::register::<Win>);

        let (closed, error) = serve(&mut rig, cx, |control| {
            control.window_open("settings", None).expect("opens");
            let closed = control.window_close("settings").expect("answers");
            (
                closed,
                control.window_snapshot("settings").expect_err("gone"),
            )
        });

        assert!(closed);
        assert!(error.message().contains("not open"), "{}", error.message());
    }

    #[gpui::test]
    fn an_unknown_window_name_is_a_state_error(cx: &mut TestAppContext) {
        let mut rig = rig(cx);

        let errors = serve(&mut rig, cx, |control| {
            [
                control.window_open("nope", None).expect_err("unknown"),
                control.window_close("nope").expect_err("unknown"),
                control.window_snapshot("nope").expect_err("unknown"),
                control
                    .window_screenshot("nope", Path::new("/tmp/x.png"))
                    .expect_err("unknown"),
            ]
        });

        for error in errors {
            assert_eq!(error.code(), -1);
            assert!(error.message().contains("'nope'"), "{}", error.message());
        }
    }

    #[gpui::test]
    fn opening_an_unregistered_window_is_a_state_error(cx: &mut TestAppContext) {
        let mut rig = rig(cx);

        let error = serve(&mut rig, cx, |control| {
            control
                .window_open("console", None)
                .expect_err("not registered")
        });

        assert_eq!(error.code(), -1);
    }

    #[cfg(not(feature = "window-screenshot"))]
    #[gpui::test]
    fn a_screenshot_without_the_renderer_names_the_feature(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(registry::register::<Win>);

        let error = serve(&mut rig, cx, |control| {
            control.window_open("settings", None).expect("opens");
            control
                .window_screenshot("settings", Path::new("/tmp/x.png"))
                .expect_err("no renderer")
        });

        assert!(
            error.message().contains("window-screenshot"),
            "{}",
            error.message()
        );
    }

    // ---- open requests ----

    #[test]
    fn only_settings_takes_a_section() {
        assert_eq!(
            open_request(WindowId::Settings, Some(&json!({"section": "gadgets"}))).expect("ok"),
            OpenRequest::Settings {
                section: Some("gadgets".into())
            }
        );
        for params in [None, Some(&json!({})), Some(&json!({"section": null}))] {
            assert_eq!(
                open_request(WindowId::Settings, params).expect("ok"),
                OpenRequest::Settings { section: None }
            );
        }
        assert_eq!(
            open_request(WindowId::Launcher, Some(&json!({"section": "x"}))).expect("ok"),
            OpenRequest::Launcher
        );
    }

    #[test]
    fn a_section_that_is_not_a_string_is_refused() {
        let error = open_request(WindowId::Settings, Some(&json!({"section": 4})))
            .expect_err("a number names no section");

        assert!(error.message().contains("'section'"), "{}", error.message());
    }

    #[test]
    fn every_window_has_an_open_request() {
        for (id, request) in [
            (WindowId::Launcher, OpenRequest::Launcher),
            (WindowId::Console, OpenRequest::Console),
            (WindowId::Update, OpenRequest::Update),
            (WindowId::Welcome, OpenRequest::Welcome),
        ] {
            assert_eq!(open_request(id, None).expect("ok"), request);
        }
    }

    // ---- commands added by models ----

    #[gpui::test]
    fn a_registered_command_runs_on_the_main_thread_with_its_params(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(|cx| {
            register_command(
                "update.status",
                |params, _cx| Ok(json!({"echo": params})),
                cx,
            );
        });

        let answer = serve(&mut rig, cx, |control| {
            control.command("update.status", &json!({"a": 1}))
        });

        assert_eq!(
            answer.expect("known").expect("ok"),
            json!({"echo": {"a": 1}})
        );
    }

    #[gpui::test]
    fn a_failing_command_reaches_the_client_as_its_error(cx: &mut TestAppContext) {
        let mut rig = rig(cx);
        cx.update(|cx| {
            register_command(
                "update.check",
                |_, _| {
                    Err(ControlError::InvalidState {
                        message: "no feed".into(),
                    })
                },
                cx,
            );
        });

        let answer = serve(&mut rig, cx, |control| {
            control.command("update.check", &Value::Null)
        });

        assert_eq!(
            answer.expect("known").expect_err("fails").message(),
            "no feed"
        );
    }

    #[gpui::test]
    fn an_unregistered_command_is_unknown(cx: &mut TestAppContext) {
        let rig = rig(cx);

        assert!(
            rig.control
                .command("update.nothing", &Value::Null)
                .is_none()
        );
    }
}
