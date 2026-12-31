// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use super::*;
use crate::host_api::clipboard::ClipboardChange;
use torchsnap_base::app_dirs::AppDirs;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::permissions::{LaunchableKind, SystemAction};

/// A registered shortcut: its settings key and what its press does.
pub type Registered = (String, Arc<dyn Fn() + Send + Sync>);

/// The directories of an app below `root`, for a test that provisions
/// gadgets.
pub fn dirs_below(root: &Path) -> AppDirs {
    let identifier = "app.torchsnap";
    AppDirs {
        home_dir: root.join("home"),
        config_dir: root.join("config"),
        data_dir: root.join("data"),
        app_config_dir: root.join("config").join(identifier),
        app_data_dir: root.join("data").join(identifier),
        app_cache_dir: root.join("cache").join(identifier),
        log_dir: root.join("logs"),
    }
}

/// Records every call.
pub struct RecordingHost {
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
    /// The callback of the clipboard watch that is open, held while it
    /// runs, as the platform holds it.
    watcher: Arc<Mutex<Option<OnChange>>>,
    watcher_changed: Arc<std::sync::Condvar>,
    /// Makes every `watch_clipboard` fail with this message.
    pub watch_error: Mutex<Option<String>>,
    /// Decides how each `register_shortcuts` call behaves, by the
    /// number of the call (from 0). The hook may block, for a test
    /// that holds a registration open.
    pub register_script: Mutex<Option<RegisterScript>>,
    /// How many times `register_shortcuts` was called.
    pub register_calls: std::sync::atomic::AtomicUsize,
    /// What `interaction_stamp` answers.
    pub stamp: Mutex<Option<UserStamp>>,
    /// Runs inside `quit`, after the call is recorded and before it
    /// returns, for a test of what happens to the caller meanwhile.
    pub on_quit: Mutex<Option<QuitHook>>,
    /// Runs inside `dark_mode` before it answers, for a test that holds
    /// the gadget's call there.
    pub on_dark_mode_read: Mutex<Option<QuitHook>>,
    /// What the next `pick_file` calls do, first to last. An empty script
    /// answers with a cancel.
    pub pick_script: Mutex<VecDeque<PickBehaviour>>,
    /// The panels `PickBehaviour::Hold` left open, oldest first: answering
    /// one is the user's choice in the panel.
    pub held_panels: Mutex<Vec<tokio::sync::oneshot::Sender<PickedPath>>>,
    /// What `system_actions` answers, every action unless a test says
    /// otherwise.
    pub system_actions: Mutex<Vec<SystemAction>>,
    /// What `dark_mode` answers.
    pub dark_mode: Mutex<Option<bool>>,
    /// Makes every started action and dark mode change fail with this
    /// message.
    pub system_action_error: Mutex<Option<String>>,
    /// Leaves started actions and dark mode changes unanswered, as a system that waits for the
    /// user does; their senders collect in `held_system_actions`.
    pub hold_system_actions: std::sync::atomic::AtomicBool,
    /// The actions left unanswered, oldest first.
    pub held_system_actions: Mutex<Vec<tokio::sync::oneshot::Sender<Result<(), HostError>>>>,
    /// What a list of launchables answers, of either kind.
    pub launchables: Mutex<Vec<HostLaunchable>>,
    /// The icons `launchable_icon` knows, by reference.
    pub launchable_icons: Mutex<BTreeMap<String, EntryIcon>>,
    /// The limit of each open of a launchable, oldest first.
    pub launchable_limits: Mutex<Vec<OpenLimit>>,
    /// Makes every list and open of launchables fail with this message.
    pub launchables_error: Mutex<Option<String>>,
    /// Leaves lists of launchables unanswered; their senders collect in
    /// `held_launchables`.
    pub hold_launchables: std::sync::atomic::AtomicBool,
    /// The lists left unanswered, oldest first.
    pub held_launchables: Mutex<Vec<LaunchablesAnswer>>,
    /// The `icon_drawn` of each list, oldest first.
    pub icon_drawn: Mutex<Vec<Box<dyn Fn() + Send>>>,
}

/// Where the answer of a list of launchables goes.
pub type LaunchablesAnswer = tokio::sync::oneshot::Sender<Result<Vec<HostLaunchable>, HostError>>;

impl Default for RecordingHost {
    fn default() -> Self {
        Self {
            system_actions: Mutex::new(SystemAction::ALL.to_vec()),
            calls: Mutex::default(),
            calls_changed: std::sync::Condvar::new(),
            open_url_error: Mutex::default(),
            clipboard: Mutex::default(),
            registrations: Mutex::default(),
            refuse: Mutex::default(),
            clipboard_error: Mutex::default(),
            watcher: Arc::default(),
            watcher_changed: Arc::default(),
            watch_error: Mutex::default(),
            register_script: Mutex::default(),
            register_calls: std::sync::atomic::AtomicUsize::new(0),
            stamp: Mutex::default(),
            on_quit: Mutex::default(),
            on_dark_mode_read: Mutex::default(),
            pick_script: Mutex::default(),
            held_panels: Mutex::default(),
            dark_mode: Mutex::new(Some(false)),
            system_action_error: Mutex::default(),
            hold_system_actions: std::sync::atomic::AtomicBool::new(false),
            held_system_actions: Mutex::default(),
            launchables: Mutex::default(),
            launchable_icons: Mutex::default(),
            launchable_limits: Mutex::default(),
            launchables_error: Mutex::default(),
            hold_launchables: std::sync::atomic::AtomicBool::new(false),
            held_launchables: Mutex::default(),
            icon_drawn: Mutex::default(),
        }
    }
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

/// What `quit` runs before it returns.
pub type QuitHook = Box<dyn FnMut() + Send>;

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

    /// The user copies: `change` reaches the watch, if one is open, on the
    /// calling thread.
    pub fn copy(&self, change: ClipboardChange) {
        if let Some(on_change) = &mut *self.watcher.lock().expect("not poisoned") {
            on_change(change);
        }
    }

    /// Waits until the watch is open, or closed. `false` when it was not
    /// within `timeout`.
    pub fn wait_until_watching(&self, watching: bool, timeout: std::time::Duration) -> bool {
        let watcher = self.watcher.lock().expect("not poisoned");
        let (_watcher, waited) = self
            .watcher_changed
            .wait_timeout_while(watcher, timeout, |watcher| watcher.is_some() != watching)
            .expect("not poisoned");
        !waited.timed_out()
    }

    /// Whether a clipboard watch is open.
    pub fn watching(&self) -> bool {
        self.watcher.lock().expect("not poisoned").is_some()
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("not poisoned").clone()
    }
}

impl RecordingHost {
    /// Answers a started action or change as the test set it up: held back,
    /// failed with its message as `error`, or done.
    fn answer_change(
        &self,
        error: fn(torchsnap_base::error::Cause) -> HostError,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        let (answer, receiver) = tokio::sync::oneshot::channel();
        if self
            .hold_system_actions
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            self.held_system_actions
                .lock()
                .expect("not poisoned")
                .push(answer);
            return receiver;
        }
        let failure = self
            .system_action_error
            .lock()
            .expect("not poisoned")
            .clone();
        let sent = answer.send(match failure {
            Some(why) => Err(error(why.into())),
            None => Ok(()),
        });
        debug_assert!(sent.is_ok(), "the receiver is still here");
        receiver
    }
}

impl SystemServices for RecordingHost {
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
    fn watch_clipboard(&self, on_change: OnChange) -> Result<WatchHandle, HostError> {
        self.record("watch_clipboard");
        if let Some(error) = self.watch_error.lock().expect("not poisoned").clone() {
            return Err(HostError::ClipboardWatch(error.into()));
        }
        *self.watcher.lock().expect("not poisoned") = Some(on_change);
        self.watcher_changed.notify_all();
        let watcher = Arc::clone(&self.watcher);
        let watcher_changed = Arc::clone(&self.watcher_changed);
        // Like the platform's watch, the drop waits for a callback that
        // runs.
        Ok(WatchHandle::new(move || {
            *watcher.lock().expect("not poisoned") = None;
            watcher_changed.notify_all();
        }))
    }
    fn system_actions(&self) -> Vec<SystemAction> {
        self.system_actions.lock().expect("not poisoned").clone()
    }
    fn start_system_action(
        &self,
        action: SystemAction,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        self.record(format!("start_system_action {}", action.name()));
        self.answer_change(HostError::SystemAction)
    }
    fn dark_mode(&self) -> Option<bool> {
        if let Some(hook) = self
            .on_dark_mode_read
            .lock()
            .expect("not poisoned")
            .as_mut()
        {
            hook();
        }
        *self.dark_mode.lock().expect("not poisoned")
    }
    fn start_set_dark_mode(
        &self,
        enabled: bool,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        self.record(format!("start_set_dark_mode {enabled}"));
        self.answer_change(HostError::DarkMode)
    }
    fn start_list_launchables(
        &self,
        kind: LaunchableKind,
        icon_drawn: Box<dyn Fn() + Send>,
    ) -> tokio::sync::oneshot::Receiver<Result<Vec<HostLaunchable>, HostError>> {
        self.icon_drawn
            .lock()
            .expect("not poisoned")
            .push(icon_drawn);
        self.record(format!("start_list_launchables {}", kind.name()));
        let (answer, receiver) = tokio::sync::oneshot::channel();
        if self
            .hold_launchables
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            self.held_launchables
                .lock()
                .expect("not poisoned")
                .push(answer);
            return receiver;
        }
        let failure = self.launchables_error.lock().expect("not poisoned").clone();
        let sent = answer.send(match failure {
            Some(why) => Err(HostError::Launchables(why.into())),
            None => Ok(self.launchables.lock().expect("not poisoned").clone()),
        });
        debug_assert!(sent.is_ok(), "the receiver is still here");
        receiver
    }
    fn open_launchable(
        &self,
        kind: LaunchableKind,
        id: &str,
        limit: &OpenLimit,
    ) -> Result<(), HostError> {
        self.record(format!("open_launchable {} {id}", kind.name()));
        self.launchable_limits
            .lock()
            .expect("not poisoned")
            .push(limit.clone());
        match self.launchables_error.lock().expect("not poisoned").clone() {
            Some(why) => Err(HostError::Launchables(why.into())),
            None => Ok(()),
        }
    }
    fn launchable_icon(&self, reference: &str) -> Option<EntryIcon> {
        self.launchable_icons
            .lock()
            .expect("not poisoned")
            .get(reference)
            .cloned()
    }
}

impl ShellServices for RecordingHost {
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
        if let Some(hook) = self.on_quit.lock().expect("not poisoned").as_mut() {
            hook();
        }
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
