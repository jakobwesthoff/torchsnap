// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::*;
use torchsnap_gadget_manifest::GadgetId;

/// A registered shortcut: its settings key and what its press does.
pub type Registered = (String, Arc<dyn Fn() + Send + Sync>);

/// Records every call and answers directory requests with paths
/// under `root`.
pub struct RecordingHost {
    root: PathBuf,
    pub calls: Mutex<Vec<String>>,
    /// Wakes `wait_for_call` on each recorded call.
    calls_changed: std::sync::Condvar,
    /// Makes every `open_url` fail with this message.
    pub open_url_error: Mutex<Option<String>>,
    pub clipboard: Mutex<Vec<(Vec<ClipContent>, WriteMarks)>>,
    pub registrations: Mutex<Vec<Registered>>,
    /// Settings keys `register_shortcuts` refuses, with the reason.
    pub refuse: Mutex<BTreeMap<String, String>>,
    pub clipboard_error: Mutex<Option<String>>,
    /// Makes every directory request fail with this message, as a
    /// host whose profile directory cannot be resolved does.
    pub directory_error: Mutex<Option<String>>,
    /// Decides how each `register_shortcuts` call behaves, by the
    /// number of the call (from 0). The hook may block, for a test
    /// that holds a registration open.
    pub register_script: Mutex<Option<RegisterScript>>,
    /// How many times `register_shortcuts` was called.
    pub register_calls: std::sync::atomic::AtomicUsize,
    /// What `interaction_stamp` answers.
    pub stamp: Mutex<Option<UserStamp>>,
    /// What the next `pick_file` calls do, first to last. An empty script
    /// answers with a cancel.
    pub pick_script: Mutex<VecDeque<PickBehaviour>>,
    /// The panels `PickBehaviour::Hold` left open, oldest first: answering
    /// one is the user's choice in the panel.
    pub held_panels: Mutex<Vec<tokio::sync::oneshot::Sender<PickedPath>>>,
}

/// What one `pick_file` call does.
pub enum PickBehaviour {
    /// The user chooses this file.
    Choose(PathBuf),
    /// The user cancels the panel.
    Cancel,
    /// No panel can be shown, for this reason.
    Fail(String),
    /// The panel stays open until the test answers it through
    /// `RecordingHost::held_panels`.
    Hold,
}

pub type RegisterScript = Arc<dyn Fn(usize) -> RegisterBehaviour + Send + Sync>;

/// What one `register_shortcuts` call does.
pub enum RegisterBehaviour {
    /// Registers and reports the refusals of `refuse`.
    Apply,
    /// The host did not answer: `Err`, with the registrations applied
    /// anyway when `applied` is set, as a closure that started before
    /// the timeout does.
    Unanswered { applied: bool },
    /// The call panics.
    Panic,
}

impl RecordingHost {
    pub fn rooted_at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            calls: Mutex::default(),
            calls_changed: std::sync::Condvar::new(),
            open_url_error: Mutex::default(),
            clipboard: Mutex::default(),
            registrations: Mutex::default(),
            refuse: Mutex::default(),
            clipboard_error: Mutex::default(),
            directory_error: Mutex::default(),
            register_script: Mutex::default(),
            register_calls: std::sync::atomic::AtomicUsize::new(0),
            stamp: Mutex::default(),
            pick_script: Mutex::default(),
            held_panels: Mutex::default(),
        }
    }

    fn directory(&self, which: &'static str, path: PathBuf) -> Result<PathBuf, HostError> {
        match self.directory_error.lock().expect("not poisoned").clone() {
            Some(message) => Err(HostError::Directory {
                which,
                source: message.into(),
            }),
            None => Ok(path),
        }
    }

    pub fn record(&self, call: impl Into<String>) {
        self.calls.lock().expect("not poisoned").push(call.into());
        self.calls_changed.notify_all();
    }

    /// Wait until `call` is recorded, for a call made on another
    /// thread. `false` when it was not within `timeout`.
    pub fn wait_for_call(&self, call: &str, timeout: std::time::Duration) -> bool {
        let calls = self.calls.lock().expect("not poisoned");
        let (_calls, waited) = self
            .calls_changed
            .wait_timeout_while(calls, timeout, |calls| {
                !calls.iter().any(|made| made == call)
            })
            .expect("not poisoned");
        !waited.timed_out()
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("not poisoned").clone()
    }
}

impl HostServices for RecordingHost {
    fn home_dir(&self) -> Result<PathBuf, HostError> {
        self.directory("home", self.root.join("home"))
    }
    fn config_dir(&self) -> Result<PathBuf, HostError> {
        self.directory("config", self.root.join("config"))
    }
    fn data_dir(&self) -> Result<PathBuf, HostError> {
        self.directory("data", self.root.join("data"))
    }
    fn app_data_dir(&self) -> Result<PathBuf, HostError> {
        self.directory("app data", self.root.join("data").join("app.torchsnap"))
    }
    fn app_cache_dir(&self) -> Result<PathBuf, HostError> {
        self.directory("app cache", self.root.join("cache").join("app.torchsnap"))
    }
    fn own_dirs(&self) -> Result<Vec<torchsnap_base::app_dirs::OwnDir>, HostError> {
        use torchsnap_base::app_dirs::OwnDir;
        Ok(vec![
            OwnDir::Data(self.app_data_dir()?),
            OwnDir::Config(
                self.directory("config", self.root.join("config").join("app.torchsnap"))?,
            ),
            OwnDir::Cache(self.app_cache_dir()?),
            OwnDir::Logs(self.directory("logs", self.root.join("logs"))?),
        ])
    }
    fn resource_dir(&self) -> Option<PathBuf> {
        None
    }
    fn open_url(&self, url: &str, _limit: &OpenLimit) -> Result<(), HostError> {
        self.record(format!("open_url {url}"));
        match self.open_url_error.lock().expect("not poisoned").clone() {
            Some(error) => Err(HostError::OpenUrl(error.into())),
            None => Ok(()),
        }
    }
    fn open_path(&self, path: &str, _limit: &OpenLimit) -> Result<(), HostError> {
        self.record(format!("open_path {path}"));
        Ok(())
    }
    fn reveal_path(&self, path: &str, _limit: &OpenLimit) -> Result<(), HostError> {
        self.record(format!("reveal_path {path}"));
        Ok(())
    }
    fn write_clipboard(
        &self,
        contents: Vec<ClipContent>,
        marks: &WriteMarks,
    ) -> Result<(), HostError> {
        if let Some(error) = self.clipboard_error.lock().expect("not poisoned").clone() {
            return Err(HostError::Clipboard(error.into()));
        }
        self.clipboard
            .lock()
            .expect("not poisoned")
            .push((contents, marks.clone()));
        Ok(())
    }
    fn pick_file(&self, prompt: &str) -> tokio::sync::oneshot::Receiver<PickedPath> {
        self.record(format!("pick_file {prompt}"));
        let (answer, panel) = tokio::sync::oneshot::channel();
        let behaviour = self
            .pick_script
            .lock()
            .expect("not poisoned")
            .pop_front()
            .unwrap_or(PickBehaviour::Cancel);
        let sent = match behaviour {
            PickBehaviour::Choose(path) => answer.send(Ok(Some(path))),
            PickBehaviour::Cancel => answer.send(Ok(None)),
            PickBehaviour::Fail(message) => answer.send(Err(HostError::PickFile(message.into()))),
            PickBehaviour::Hold => {
                self.held_panels.lock().expect("not poisoned").push(answer);
                Ok(())
            }
        };
        debug_assert!(sent.is_ok(), "the receiver is still here");
        panel
    }
    fn quit(&self) {
        self.record("quit");
    }
    fn show_settings(&self, gadget_id: Option<&GadgetId>) {
        self.record(format!(
            "show_settings {:?}",
            gadget_id.map(GadgetId::as_str)
        ));
    }
    fn show_devtools(&self) {
        self.record("show_devtools");
    }
    fn check_for_updates(&self) {
        self.record("check_for_updates");
    }
    fn on_launcher_shortcut(&self) {
        self.record("on_launcher_shortcut");
    }
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &GadgetId,
        request: crate::host_api::commands::types::ViewRequest,
    ) {
        self.record(format!(
            "show_view {gadget_id} {} {:?} {:?}",
            request.view, request.argument, request.query
        ));
    }
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> Result<BTreeMap<String, SharedError>, HostError> {
        let call = self
            .register_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // The lock is released before the hook runs, since a hook may
        // block.
        let script = self.register_script.lock().expect("not poisoned").clone();
        let behaviour = script.map_or(RegisterBehaviour::Apply, |script| script(call));
        let mut stored = self.registrations.lock().expect("not poisoned");
        match behaviour {
            RegisterBehaviour::Apply => {}
            RegisterBehaviour::Unanswered { applied } => {
                if applied {
                    *stored = registrations
                        .into_iter()
                        .map(|registration| (registration.settings_key, registration.on_press))
                        .collect();
                }
                return Err(HostError::Shortcuts(Box::new(std::io::Error::other(
                    "the app did not answer in time",
                ))));
            }
            RegisterBehaviour::Panic => {
                drop(stored);
                panic!("the registration panics, as scripted");
            }
        }
        let refuse = self.refuse.lock().expect("not poisoned").clone();
        let mut rejected = BTreeMap::new();
        stored.clear();
        for registration in registrations {
            match refuse.get(&registration.settings_key) {
                Some(reason) => {
                    rejected.insert(registration.settings_key, SharedError::msg(reason.clone()));
                }
                None => stored.push((registration.settings_key, registration.on_press)),
            }
        }
        Ok(rejected)
    }
    fn emit(&self, event: HostEvent) {
        self.record(format!("emit {event:?}"));
    }
    fn interaction_stamp(&self) -> Option<UserStamp> {
        *self.stamp.lock().expect("not poisoned")
    }
    fn apply_gadget_effects(
        &self,
        gadget_id: &GadgetId,
        stamp: Option<UserStamp>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    ) {
        let names: Vec<_> = effects
            .iter()
            .map(torchsnap_gadget_ui::Effect::name)
            .collect();
        self.record(format!(
            "apply_gadget_effects {gadget_id} {:?} {names:?}",
            stamp.map(|stamp| stamp.value)
        ));
    }
}
