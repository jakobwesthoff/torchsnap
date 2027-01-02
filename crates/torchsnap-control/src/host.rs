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
use torchsnap_gadget_manifest::{EntryRef, GadgetId};

use super::handler::ControlError;
use super::snapshot::LauncherSnapshot;
use super::view_trace::Answer as ViewTraceAnswer;

pub trait ControlHost: Send + Sync + 'static {
    /// Where the server listens. The host makes sure its directory
    /// exists before the server starts.
    fn socket_path(&self) -> PathBuf;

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

    /// Press and release `chord`, such as `cmd-enter`, in the open launcher
    /// as if the user had. An error when the launcher is not open or no key
    /// has that name.
    fn press_key(&self, chord: &str) -> Result<(), ControlError>;

    /// Select `target` in the open launcher as a move of the user does. An
    /// error when the launcher does not list it.
    fn select(&self, target: &EntryTarget) -> Result<(), ControlError>;

    /// Run the action in `slot` of `target`, and wait until it has ended.
    /// `slot` is a name from the `actions` of a snapshot. An error means
    /// that the action did not run, or for `Unanswered` that nobody knows.
    fn run(&self, target: &EntryTarget, slot: &str) -> Result<RunReport, ControlError>;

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
    fn windows(&self) -> Result<Vec<WindowInfo>, ControlError>;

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

// =========================================================
// What a request names
// =========================================================

/// One thing the user can select in the launcher, by the ids `snapshot`
/// reports. A gadget may give a row and its inline view the same text, so
/// the two are told apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryTarget {
    /// A row of the result list.
    Row(EntryRef),
    /// The inline view above the list.
    Inline { owner: GadgetId, key: String },
}

fn no_windows() -> ControlError {
    ControlError::InvalidState {
        message: "this host has no window commands".to_string(),
    }
}

// =========================================================
// Answers
// =========================================================

/// What became of an action that `run` started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RunReport {
    /// It ran, and the launcher stays.
    KeptOpen,
    /// It ran and asked to close the launcher.
    Dismissed,
    /// It ran and asked for this view of its gadget.
    OpenView { view: String },
    /// It failed, with the sentence the user reads.
    Failed { message: String },
    /// It is destructive, and the launcher asks the user first.
    WaitsForConfirmation,
}

/// The `status` answer.
#[derive(Debug, Serialize, PartialEq)]
pub struct StatusReport {
    pub visible: bool,
    pub focused: bool,
    /// Whether `show`, `query` and `dismiss` can drive the launcher.
    pub ready: bool,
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
