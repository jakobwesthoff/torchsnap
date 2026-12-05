// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Control host of the Tauri app
//
// Answers the control server's methods from the launcher window and
// its webview.
//
// All platform panel operations (show, hide, is_visible) must run on
// the main thread on macOS. The server calls the host on a
// blocking-pool thread, so these go through `on_main_thread`, which
// hops to the main thread and blocks on a channel for the result.
// =========================================================

use std::path::PathBuf;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use super::snapshot::SNAPSHOT_TIMEOUT;
use super::{ControlChannelState, ControlCommand};
use crate::LauncherLayoutState;
use crate::control::handler::ControlError;
use crate::control::host::{
    BuildInfo, ControlHost, DisplayInfo, HostInfo, StatusReport, WindowInfo,
};
use crate::control::snapshot::LauncherSnapshot;
use crate::shell::{LauncherPanel as _, PlatformLauncherPanel, TrayId};
use crate::{hide_launcher, request_launcher_dismiss, show_launcher};

/// The version and git hash embedded at compile time.
pub(crate) const BUILD_INFO: BuildInfo = BuildInfo {
    version: env!("CARGO_PKG_VERSION"),
    git_hash: env!("GIT_HASH"),
};

pub struct TauriControlHost {
    app: AppHandle,
}

impl TauriControlHost {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

/// Run a closure on the main thread and block until it completes,
/// returning its result. Needed because AppKit/NSPanel calls must
/// happen on the main thread, but control handlers execute on a
/// blocking-pool thread.
fn on_main_thread<Rt, F, R>(app: &AppHandle<Rt>, f: F) -> Result<R, ControlError>
where
    Rt: Runtime,
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| ControlError::Internal {
        message: format!("dispatch to main thread: {e:#}"),
    })?;

    rx.recv().map_err(|_| ControlError::Internal {
        message: "main thread closure dropped without sending result".to_string(),
    })
}

fn internal(error: anyhow::Error) -> ControlError {
    ControlError::Internal {
        message: format!("{error:#}"),
    }
}

impl ControlHost for TauriControlHost {
    fn socket_path(&self) -> PathBuf {
        socket_path(&self.app)
    }

    fn status(&self) -> Result<StatusReport, ControlError> {
        // Read together, so the pair describes one moment.
        let handle = self.app.clone();
        let (visible, focused) = on_main_thread(&self.app, move || {
            anyhow::Ok((
                PlatformLauncherPanel::is_visible(&handle)?,
                PlatformLauncherPanel::is_focused(&handle)?,
            ))
        })?
        .map_err(internal)?;

        let launcher = self.app.state::<LauncherLayoutState>();
        Ok(StatusReport {
            visible,
            focused,
            ready: ready(
                launcher.get().is_some(),
                self.app.state::<ControlChannelState>().is_subscribed(),
            ),
            target_monitor: launcher.target_monitor(),
        })
    }

    fn show(&self) -> Result<(), ControlError> {
        let layout = *self
            .app
            .state::<LauncherLayoutState>()
            .get()
            .ok_or_else(|| ControlError::Internal {
                message: "launcher layout not yet received from frontend".to_string(),
            })?;

        let handle = self.app.clone();
        on_main_thread(&self.app, move || {
            crate::position_launcher_on_cursor_monitor(&handle, &layout);
            show_launcher(&handle)
        })?
        .map_err(internal)
    }

    fn hide(&self) -> Result<(), ControlError> {
        let handle = self.app.clone();
        on_main_thread(&self.app, move || hide_launcher(&handle))
    }

    fn toggle(&self) -> Result<(), ControlError> {
        let handle = self.app.clone();
        on_main_thread(&self.app, move || crate::toggle_launcher_window(&handle))
    }

    /// Pushes a Dismiss command through the control channel so the
    /// frontend clears its query and selection, then asks the platform
    /// dismiss path to hide the window. On Linux the hide is driven by
    /// the frontend after it blanks its root element; on macOS and
    /// Windows the hide happens synchronously.
    fn dismiss(&self) -> Result<(), ControlError> {
        // Without a frontend nothing would hide on Linux, where the
        // frontend drives the hide, so the launcher is left as it is on
        // every platform.
        self.app
            .state::<ControlChannelState>()
            .deliver(ControlCommand::Dismiss)?;

        let handle = self.app.clone();
        on_main_thread(&self.app, move || request_launcher_dismiss(&handle))
    }

    fn set_query(&self, text: &str) -> Result<(), ControlError> {
        set_query(&self.app, text)
    }

    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
        snapshot(&self.app, SNAPSHOT_TIMEOUT)
    }

    fn windows(&self) -> Vec<WindowInfo> {
        list_windows(&self.app)
    }

    fn info(&self) -> Result<HostInfo, ControlError> {
        host_info(&self.app)
    }
}

// =========================================================
// Method implementations
//
// Generic over the runtime where they need no panel, so tests can run
// them on Tauri's mock runtime.
// =========================================================

fn socket_path<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    app.path()
        .app_data_dir()
        .expect("resolve app data dir")
        .join("control.sock")
}

/// `show` needs the layout and `query`/`dismiss` a subscribed
/// frontend; with both, the launcher can be driven.
fn ready(layout_received: bool, frontend_subscribed: bool) -> bool {
    layout_received && frontend_subscribed
}

fn set_query<R: Runtime>(app: &AppHandle<R>, text: &str) -> Result<(), ControlError> {
    app.state::<ControlChannelState>()
        .deliver(ControlCommand::SetQuery {
            text: text.to_string(),
        })
}

fn snapshot<R: Runtime>(
    app: &AppHandle<R>,
    timeout: Duration,
) -> Result<LauncherSnapshot, ControlError> {
    Ok(app
        .state::<ControlChannelState>()
        .request_snapshot(timeout)?)
}

/// Every open webview window, sorted by label. Tauri's window getters
/// go through the event loop and are safe to call from the server's
/// thread.
fn list_windows<R: Runtime>(app: &AppHandle<R>) -> Vec<WindowInfo> {
    let mut windows: Vec<WindowInfo> = app
        .webview_windows()
        .into_iter()
        .filter_map(|(label, window)| {
            window_info(
                label,
                window.title(),
                window.is_visible(),
                window.is_focused(),
            )
        })
        .collect();
    windows.sort_by(|a, b| a.label.cmp(&b.label));
    windows
}

/// A window whose getters fail was destroyed after it was listed; it is
/// left out.
fn window_info(
    label: String,
    title: tauri::Result<String>,
    visible: tauri::Result<bool>,
    focused: tauri::Result<bool>,
) -> Option<WindowInfo> {
    Some(WindowInfo {
        label,
        title: title.ok()?,
        visible: visible.ok()?,
        focused: focused.ok()?,
    })
}

fn host_info<R: Runtime>(app: &AppHandle<R>) -> Result<HostInfo, ControlError> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| ControlError::Internal {
            message: format!("resolve app data dir: {e}"),
        })?;
    Ok(HostInfo {
        build: BUILD_INFO,
        data_dir,
        // The tray keeps Tauri's default id, `{pid}-{counter}`; on
        // Linux the AppIndicator is named after it. `None` when no tray
        // was built, which `setup()` does not allow; a test app has
        // none.
        tray_id: app.try_state::<TrayId>().map(|id| id.0.clone()),
        display: display(app)?,
    })
}

/// The display GDK opened for the app's windows. GDK is not thread
/// safe, so it is read on the main thread.
#[cfg(target_os = "linux")]
fn display<R: Runtime>(app: &AppHandle<R>) -> Result<Option<DisplayInfo>, ControlError> {
    on_main_thread(app, || {
        use gdk::prelude::*;
        gdk::Display::default().map(|display| DisplayInfo {
            backend: display_backend(display.type_().name()),
            name: display.name().to_string(),
        })
    })
}

#[cfg(not(target_os = "linux"))]
fn display<R: Runtime>(_app: &AppHandle<R>) -> Result<Option<DisplayInfo>, ControlError> {
    Ok(None)
}

/// The name of the GDK backend whose display has GObject type
/// `type_name`.
#[cfg(any(target_os = "linux", test))]
fn display_backend(type_name: &str) -> String {
    match type_name {
        "GdkWaylandDisplay" => "wayland".to_string(),
        "GdkX11Display" => "x11".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use tauri::ipc::Channel;
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

    use super::*;
    use crate::frontend_control::test_channels::{body_json, recording};

    fn app() -> tauri::App<MockRuntime> {
        let app = mock_builder()
            .build(mock_context(noop_assets()))
            .expect("mock app builds");
        app.manage(ControlChannelState::new());
        app
    }

    fn app_with_windows(labels: &[&str]) -> tauri::App<MockRuntime> {
        let app = app();
        for label in labels {
            tauri::WebviewWindowBuilder::new(&app, *label, Default::default())
                .build()
                .expect("mock window builds");
        }
        app
    }

    // -------------------------------------------------------
    // on_main_thread
    // -------------------------------------------------------

    #[test]
    fn on_main_thread_returns_the_closure_result() {
        let app = app();

        assert_eq!(on_main_thread(app.handle(), || 42).expect("dispatched"), 42);
    }

    // -------------------------------------------------------
    // status
    // -------------------------------------------------------

    #[test]
    fn ready_needs_layout_and_frontend() {
        assert!(ready(true, true));
    }

    #[test]
    fn not_ready_without_layout() {
        assert!(!ready(false, true));
    }

    #[test]
    fn not_ready_without_frontend() {
        assert!(!ready(true, false));
    }

    // -------------------------------------------------------
    // query
    // -------------------------------------------------------

    #[test]
    fn query_without_a_frontend_is_invalid_state() {
        let app = app();

        let error = set_query(app.handle(), "firefox").expect_err("no frontend is subscribed");

        assert_eq!(error.code(), -1);
        assert_eq!(error.message(), "launcher frontend is not connected");
    }

    #[test]
    fn query_hands_the_text_to_the_frontend() {
        let app = app();
        let (channel, received) = recording();
        app.state::<ControlChannelState>().set(channel);

        set_query(app.handle(), "firefox").expect("query succeeds");

        assert_eq!(
            *received.lock().expect("test lock"),
            vec![r#"{"type":"setQuery","text":"firefox"}"#.to_string()]
        );
    }

    // -------------------------------------------------------
    // snapshot
    // -------------------------------------------------------

    #[test]
    fn snapshot_without_a_frontend_is_invalid_state() {
        let app = app();

        let error = snapshot(app.handle(), Duration::from_secs(30)).expect_err("no frontend");

        assert_eq!(error.code(), -1);
    }

    #[test]
    fn snapshot_answers_with_the_frontend_report() {
        let app = app();
        let handle = app.handle().clone();
        let reported = Arc::new(json!({
            "query": "fire",
            "searching": true,
            "results": [],
            "selectedIndex": null,
            "inlineView": null,
            "inlineViewSelected": false,
            "gadgetView": {"gadgetId": "calculator", "view": "Result"},
            "contentVisible": true,
            "inputFocused": false,
        }));
        let answer = Arc::clone(&reported);
        app.state::<ControlChannelState>()
            .set(Channel::new(move |body| {
                let message: Value = serde_json::from_str(&body_json(body)).expect("JSON");
                let id = message["requestId"].as_u64().expect("request id");
                let parsed = serde_json::from_value((*answer).clone()).expect("valid snapshot");
                handle
                    .state::<ControlChannelState>()
                    .complete_snapshot(id, Ok(parsed));
                Ok(())
            }));

        let snapshot = snapshot(app.handle(), Duration::from_secs(30)).expect("answered");

        assert_eq!(
            serde_json::to_value(snapshot).expect("serializes"),
            *reported
        );
    }

    // -------------------------------------------------------
    // windows
    // -------------------------------------------------------

    // The mock runtime reports every window as visible, unfocused and
    // untitled.
    fn mock_window(label: &str) -> WindowInfo {
        WindowInfo {
            label: label.into(),
            title: String::new(),
            visible: true,
            focused: false,
        }
    }

    #[test]
    fn lists_every_window_sorted_by_label() {
        let app = app_with_windows(&["settings", "main"]);

        assert_eq!(
            list_windows(app.handle()),
            vec![mock_window("main"), mock_window("settings")]
        );
    }

    #[test]
    fn no_windows_gives_an_empty_list() {
        let app = app_with_windows(&[]);

        assert_eq!(list_windows(app.handle()), Vec::new());
    }

    #[test]
    fn window_info_skips_a_window_whose_getter_fails() {
        assert_eq!(
            window_info(
                "settings".into(),
                Ok("Torchsnap Settings".into()),
                Err(tauri::Error::WebviewNotFound),
                Ok(false),
            ),
            None
        );
    }

    #[test]
    fn window_info_keeps_a_readable_window() {
        assert_eq!(
            window_info(
                "settings".into(),
                Ok("Torchsnap Settings".into()),
                Ok(true),
                Ok(true),
            ),
            Some(WindowInfo {
                label: "settings".into(),
                title: "Torchsnap Settings".into(),
                visible: true,
                focused: true,
            })
        );
    }

    // -------------------------------------------------------
    // info
    // -------------------------------------------------------

    #[test]
    fn info_carries_the_compiled_in_build() {
        let app = app();

        let info = host_info(app.handle()).expect("info");

        assert_eq!(info.build.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.build.git_hash, env!("GIT_HASH"));
    }

    #[test]
    fn info_names_the_data_folder_and_the_socket_in_it() {
        let app = app();

        let info = host_info(app.handle()).expect("info");

        assert_eq!(
            info.data_dir,
            app.path().app_data_dir().expect("data dir resolves")
        );
        assert_eq!(
            socket_path(app.handle()),
            info.data_dir.join("control.sock")
        );
    }

    #[test]
    fn info_has_no_tray_id_without_a_tray() {
        let app = app();

        assert_eq!(host_info(app.handle()).expect("info").tray_id, None);
    }

    #[test]
    fn info_reports_the_tray_id() {
        let app = app();
        app.manage(TrayId("4242-1".into()));

        assert_eq!(
            host_info(app.handle()).expect("info").tray_id,
            Some("4242-1".to_string())
        );
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn info_has_no_display_outside_linux() {
        let app = app();

        assert_eq!(host_info(app.handle()).expect("info").display, None);
    }

    #[test]
    fn display_backend_names_wayland() {
        assert_eq!(display_backend("GdkWaylandDisplay"), "wayland");
    }

    #[test]
    fn display_backend_names_x11() {
        assert_eq!(display_backend("GdkX11Display"), "x11");
    }

    #[test]
    fn display_backend_keeps_another_backend_by_type_name() {
        assert_eq!(display_backend("GdkBroadwayDisplay"), "GdkBroadwayDisplay");
    }
}
