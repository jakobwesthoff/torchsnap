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

pub trait ControlHost: Send + Sync + 'static {
    /// Where the server listens (`<app data dir>/control.sock`).
    fn socket_path(&self) -> PathBuf;

    /// Makes the directory of `socket_path` ready to bind in. The server
    /// calls it before it binds, and again before it binds a vanished
    /// socket file anew, since the directory can be gone or replaced by
    /// then. An error keeps the server from binding. A host whose socket
    /// directory always exists leaves the default.
    fn prepare_socket_dir(&self) -> std::io::Result<()> {
        Ok(())
    }

    fn status(&self) -> Result<StatusReport, ControlError>;

    /// How often the launcher was shown since the host started, which
    /// `status` reports as `shownCount`. A harness that waits for a show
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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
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
pub(crate) mod testing {
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A host that records the calls it receives and answers with what a
    /// test configured.
    #[derive(Default)]
    pub(crate) struct MockControlHost {
        pub calls: Mutex<Vec<String>>,
        /// Called methods answer with this error when set.
        pub fail_with: Mutex<Option<fn() -> ControlError>>,
        pub status: Mutex<Option<StatusReport>>,
        /// `status` reports this as `shownCount` when set.
        pub shown: Mutex<Option<u64>>,
        /// What `window_close` answers, oldest first; `true` when empty.
        pub close_answers: Mutex<Vec<bool>>,
        pub window_snapshot: Mutex<Option<Value>>,
        /// What `command` answers for the method `extra`; unknown otherwise.
        pub extra: Mutex<Option<(String, Value)>>,
        pub snapshot: Mutex<Option<LauncherSnapshot>>,
        pub windows: Mutex<Vec<WindowInfo>>,
        /// Where `socket_path` points; `/data/control.sock` when unset.
        pub socket: Mutex<Option<PathBuf>>,
        /// Runs inside `socket_path`, before it answers. A test blocks in it
        /// to hold the server start at the point where it asks for the path.
        pub socket_path_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
        /// Runs inside `prepare_socket_dir`, before it does anything else. A
        /// test blocks in it to hold a server at the point where it
        /// prepares the directory.
        pub prepare_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
        /// How often `prepare_socket_dir` was called.
        pub prepare_calls: AtomicUsize,
        /// The first this many calls of `prepare_socket_dir` fail.
        pub prepare_failures: AtomicUsize,
        /// The directory `prepare_socket_dir` creates when it succeeds.
        pub prepare_creates: Mutex<Option<PathBuf>>,
    }

    impl MockControlHost {
        fn record(&self, call: impl Into<String>) -> Result<(), ControlError> {
            self.calls.lock().expect("not poisoned").push(call.into());
            match *self.fail_with.lock().expect("not poisoned") {
                Some(error) => Err(error()),
                None => Ok(()),
            }
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("not poisoned").clone()
        }
    }

    impl ControlHost for MockControlHost {
        fn prepare_socket_dir(&self) -> std::io::Result<()> {
            use std::sync::atomic::Ordering;

            // Cloned out so the hook can block without holding the lock.
            let hook = self.prepare_hook.lock().expect("not poisoned").clone();
            if let Some(hook) = hook {
                hook();
            }
            let call = self.prepare_calls.fetch_add(1, Ordering::SeqCst);
            if call < self.prepare_failures.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("the directory is refused"));
            }
            match self.prepare_creates.lock().expect("not poisoned").as_ref() {
                Some(dir) => std::fs::create_dir_all(dir),
                None => Ok(()),
            }
        }

        fn socket_path(&self) -> PathBuf {
            // Cloned out so the hook can block without holding the lock.
            let hook = self.socket_path_hook.lock().expect("not poisoned").clone();
            if let Some(hook) = hook {
                hook();
            }
            self.socket
                .lock()
                .expect("not poisoned")
                .clone()
                .unwrap_or_else(|| PathBuf::from("/data/control.sock"))
        }

        fn status(&self) -> Result<StatusReport, ControlError> {
            self.record("status")?;
            Ok(self
                .status
                .lock()
                .expect("not poisoned")
                .take()
                .unwrap_or(StatusReport {
                    visible: false,
                    focused: false,
                    ready: true,
                    target_monitor: None,
                }))
        }

        fn shown_count(&self) -> Option<u64> {
            *self.shown.lock().expect("not poisoned")
        }

        fn show(&self) -> Result<(), ControlError> {
            self.record("show")
        }

        fn hide(&self) -> Result<(), ControlError> {
            self.record("hide")
        }

        fn toggle(&self) -> Result<(), ControlError> {
            self.record("toggle")
        }

        fn dismiss(&self) -> Result<(), ControlError> {
            self.record("dismiss")
        }

        fn set_query(&self, text: &str) -> Result<(), ControlError> {
            self.record(format!("set_query {text}"))
        }

        fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
            self.record("snapshot")?;
            Ok(self
                .snapshot
                .lock()
                .expect("not poisoned")
                .take()
                .expect("the test configured a snapshot"))
        }

        fn windows(&self) -> Vec<WindowInfo> {
            std::mem::take(&mut *self.windows.lock().expect("not poisoned"))
        }

        fn window_open(&self, id: &str, params: Option<&Value>) -> Result<(), ControlError> {
            let params = params.map_or_else(|| "none".to_string(), Value::to_string);
            self.record(format!("window_open {id} {params}"))
        }

        fn window_close(&self, id: &str) -> Result<bool, ControlError> {
            self.record(format!("window_close {id}"))?;
            let mut answers = self.close_answers.lock().expect("not poisoned");
            Ok(if answers.is_empty() {
                true
            } else {
                answers.remove(0)
            })
        }

        fn window_snapshot(&self, id: &str) -> Result<Value, ControlError> {
            self.record(format!("window_snapshot {id}"))?;
            Ok(self
                .window_snapshot
                .lock()
                .expect("not poisoned")
                .take()
                .expect("the test configured a window snapshot"))
        }

        fn window_screenshot(&self, id: &str, path: &Path) -> Result<(), ControlError> {
            self.record(format!("window_screenshot {id} {}", path.display()))
        }

        fn command(&self, method: &str, params: &Value) -> Option<Result<Value, ControlError>> {
            let extra = self.extra.lock().expect("not poisoned");
            let (name, answer) = extra.as_ref()?;
            if name != method {
                return None;
            }
            self.calls
                .lock()
                .expect("not poisoned")
                .push(format!("command {method} {params}"));
            Some(Ok(answer.clone()))
        }

        fn info(&self) -> Result<HostInfo, ControlError> {
            self.record("info")?;
            Ok(HostInfo {
                build: BuildInfo {
                    version: "1.2.3",
                    git_hash: "abc1234",
                },
                data_dir: PathBuf::from("/data"),
                tray_id: Some("77-1".to_string()),
                display: None,
            })
        }
    }
}
