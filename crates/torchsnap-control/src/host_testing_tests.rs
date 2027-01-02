// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
    /// `status` reports this as `shown_count` when set.
    pub shown: Mutex<Option<u64>>,
    /// What `window_close` answers, oldest first; `true` when empty.
    pub close_answers: Mutex<Vec<bool>>,
    pub window_snapshot: Mutex<Option<Value>>,
    /// What `command` answers for the method `extra`; unknown otherwise.
    pub extra: Mutex<Option<(String, Value)>>,
    /// What `run` answers; `KeptOpen` when unset.
    pub run_report: Mutex<Option<RunReport>>,
    pub snapshot: Mutex<Option<LauncherSnapshot>>,
    /// What `view_trace` answers; an empty trace when unset.
    pub view_trace: Mutex<Option<ViewTraceAnswer>>,
    pub windows: Mutex<Vec<WindowInfo>>,
    /// Where `socket_path` points; `/data/control.sock` when unset.
    pub socket: Mutex<Option<PathBuf>>,
    /// Runs inside `socket_path`, before it answers. A test blocks in it
    /// to hold the server start at the point where it asks for the path.
    pub socket_path_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// How often `socket_path` was asked, once for each server start.
    pub socket_path_calls: AtomicUsize,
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

/// `target` in the record of calls.
fn named(target: &EntryTarget) -> String {
    match target {
        EntryTarget::Row(entry) => format!("row {entry}"),
        EntryTarget::Inline { owner, key } => format!("inline {owner}/{key}"),
    }
}

impl ControlHost for MockControlHost {
    fn socket_path(&self) -> PathBuf {
        self.socket_path_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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

    fn press_key(&self, chord: &str) -> Result<(), ControlError> {
        self.record(format!("press_key {chord}"))
    }

    fn select(&self, target: &EntryTarget) -> Result<(), ControlError> {
        self.record(format!("select {}", named(target)))
    }

    fn run(&self, target: &EntryTarget, slot: &str) -> Result<RunReport, ControlError> {
        self.record(format!("run {} {slot}", named(target)))?;
        Ok(self
            .run_report
            .lock()
            .expect("not poisoned")
            .take()
            .unwrap_or(RunReport::KeptOpen))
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

    fn view_trace(&self, since: Option<u64>) -> Result<ViewTraceAnswer, ControlError> {
        self.record(format!("view_trace {since:?}"))?;
        Ok(self
            .view_trace
            .lock()
            .expect("not poisoned")
            .take()
            .unwrap_or(ViewTraceAnswer {
                events: Vec::new(),
                next: 0,
                dropped: 0,
            }))
    }

    fn windows(&self) -> Result<Vec<WindowInfo>, ControlError> {
        self.record("windows")?;
        Ok(std::mem::take(
            &mut *self.windows.lock().expect("not poisoned"),
        ))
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
