// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Control host
//
// What the control server asks of the program that embeds it.
// `torchsnap-app` answers from its windows. Every method may block (a
// main-thread hop) because the server calls them on the blocking
// pool.
// =========================================================

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::handler::ControlError;
use super::snapshot::LauncherSnapshot;
use super::view_trace::Answer as ViewTraceAnswer;

pub trait ControlHost: Send + Sync + 'static {
    /// Where the server listens (`<app data dir>/control.sock`).
    fn socket_path(&self) -> PathBuf;

    /// Makes the directory of `socket_path` ready to bind in. The server
    /// calls it before it binds. An error keeps the server from binding.
    /// A host whose socket directory always exists leaves the default.
    fn prepare_socket_dir(&self) -> std::io::Result<()> {
        Ok(())
    }

    fn status(&self) -> Result<StatusReport, ControlError>;

    /// How often the launcher was shown since the host started, which
    /// `status` reports as `shown_count`. A harness that waits for a show
    /// compares it with the value it read before. `None` for a host that
    /// does not count.
    fn shown_count(&self) -> Option<u64> {
        None
    }

    /// Position the launcher on the monitor under the cursor and show
    /// it. An error when the launcher is not ready to be shown.
    fn show(&self) -> Result<(), ControlError>;

    /// Hide the launcher without resetting its state.
    fn hide(&self) -> Result<(), ControlError>;

    fn toggle(&self) -> Result<(), ControlError>;

    /// Reset the launcher's state, then hide it. An error when nothing
    /// could take the reset, so the launcher is left as it is.
    fn dismiss(&self) -> Result<(), ControlError>;

    /// Put `text` in the search input and run the search as if it were
    /// typed. Returns without waiting for results.
    fn set_query(&self, text: &str) -> Result<(), ControlError>;

    /// What the launcher shows right now.
    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError>;

    /// The steps of a gadget view's round trip recorded after `since`
    /// (all kept ones for `None`). An error when `since` names a step not
    /// recorded yet, or when the host keeps no trace.
    fn view_trace(&self, since: Option<u64>) -> Result<ViewTraceAnswer, ControlError> {
        let _ = since;
        Err(ControlError::InvalidState {
            message: "this host keeps no view trace".to_string(),
        })
    }

    /// Every kind of window the host has, open or not, in any order: the
    /// `windows` handler sorts them by label. A hidden launcher is a
    /// window that is not open.
    fn windows(&self) -> Vec<WindowInfo>;

    fn info(&self) -> Result<HostInfo, ControlError>;

    /// Opens the window `id` (a label from `windows`, or the window's
    /// name in lower case), with `params` for the windows that take any.
    /// An open window is brought forward.
    fn window_open(&self, id: &str, params: Option<&Value>) -> Result<(), ControlError> {
        let _ = (id, params);
        Err(no_windows())
    }

    /// Closes the window `id`. `false` when the window refused to close or
    /// was not open.
    fn window_close(&self, id: &str) -> Result<bool, ControlError> {
        let _ = id;
        Err(no_windows())
    }

    /// The structured state of the open window `id`.
    fn window_snapshot(&self, id: &str) -> Result<Value, ControlError> {
        let _ = id;
        Err(no_windows())
    }

    /// Renders the open window `id` to a PNG file at `path`.
    fn window_screenshot(&self, id: &str, path: &Path) -> Result<(), ControlError> {
        let _ = (id, path);
        Err(no_windows())
    }

    /// A method the host adds to the built-in ones, such as the update
    /// commands, which live with the model that answers them. `None` when
    /// the host has no such method.
    fn command(&self, method: &str, params: &Value) -> Option<Result<Value, ControlError>> {
        let _ = (method, params);
        None
    }
}

fn no_windows() -> ControlError {
    ControlError::InvalidState {
        message: "this host has no window commands".to_string(),
    }
}

// =========================================================
// Answers
// =========================================================

/// The `status` answer.
#[derive(Debug, Serialize, PartialEq)]
pub struct StatusReport {
    pub visible: bool,
    pub focused: bool,
    /// Whether `show`, `query` and `dismiss` can drive the launcher.
    pub ready: bool,
    /// Where the launcher was aimed, not where the compositor put it;
    /// `None` before the first placement.
    pub target_monitor: Option<TargetMonitor>,
}

/// The monitor the launcher was last placed on, in the logical units
/// the placement computes with: the reported position and size divided
/// by the monitor's scale factor. `name` and `scale_factor` are the
/// windowing toolkit's; on Linux the name is GTK's model string, which
/// may be missing or repeat for identical panels.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetMonitor {
    pub name: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_factor: f64,
}

/// One kind of window, open or not, for the `windows` answer.
#[derive(Debug, PartialEq, Serialize)]
pub struct WindowInfo {
    pub label: String,
    /// The title the app gives the window, also while it is closed.
    pub title: String,
    pub open: bool,
    pub focused: bool,
}

/// The version and git hash of a build, as the control API's `info`
/// reports them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BuildInfo {
    pub version: &'static str,
    pub git_hash: &'static str,
}

/// The display a Linux build is connected to.
#[derive(Debug, PartialEq, Serialize)]
pub struct DisplayInfo {
    /// `wayland` or `x11`; another backend by its type name.
    pub backend: String,
    /// The display, such as `wayland-0` or `:0`.
    pub name: String,
}

/// What `info` needs from the host. The server adds the process id and
/// the socket path.
#[derive(Debug)]
pub struct HostInfo {
    pub build: BuildInfo,
    pub data_dir: PathBuf,
    /// `None` when the host has no tray.
    pub tray_id: Option<String>,
    /// `None` on platforms other than Linux.
    pub display: Option<DisplayInfo>,
}

// =========================================================
// Test double
// =========================================================

#[cfg(test)]
#[path = "host_testing_tests.rs"]
pub(crate) mod testing;
