// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host services
//
// Everything the core needs from the program that embeds it and
// cannot do itself: where the app's directories are, opening URLs and
// paths, the clipboard, windows, global shortcuts and the events the
// Settings UI listens to. `torchsnap-app` implements this trait over
// `torchsnap-platform` and its window registry.
// =========================================================

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crate::error::{Cause, Chain, SharedError};
use crate::gadgets::UserStamp;
use crate::shortcuts::Shortcut;

/// What a host service could not do. The variant says which service
/// failed, for a caller that branches on it, and the source is what the
/// host reported.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    /// The host cannot name one of the app's directories.
    #[error("the host cannot provide the {which} directory")]
    Directory {
        which: &'static str,
        #[source]
        source: Cause,
    },
    #[error("open the URL")]
    OpenUrl(#[source] Cause),
    #[error("open the path")]
    OpenPath(#[source] Cause),
    #[error("reveal the path")]
    RevealPath(#[source] Cause),
    #[error("write to the clipboard")]
    Clipboard(#[source] Cause),
    /// The host could not carry out a shortcut registration. The
    /// outcome is unknown: the host may or may not have applied the
    /// registrations.
    #[error("register the shortcuts")]
    Shortcuts(#[source] Cause),
}

impl HostError {
    /// The host's cause without the variant around it, for an error that
    /// words the step itself.
    pub fn into_cause(self) -> Cause {
        match self {
            Self::Directory { source, .. }
            | Self::OpenUrl(source)
            | Self::OpenPath(source)
            | Self::RevealPath(source)
            | Self::Clipboard(source)
            | Self::Shortcuts(source) => source,
        }
    }

    /// What the host reported, its causes on one line and without the
    /// variant's own words. Gadgets see this text, so it stays what the
    /// host's message was before the error had a type.
    pub fn reported(&self) -> String {
        match std::error::Error::source(self) {
            Some(cause) => Chain(cause).to_string(),
            None => self.to_string(),
        }
    }
}

/// An event the host announces to its UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEvent {
    /// The shortcut problems Settings shows changed
    /// (`GadgetHost::shortcut_problems`).
    ShortcutProblemsChanged,
    /// The gadgets that failed to start, crashed, reported a problem or
    /// started or stopped running changed (`GadgetHost::enable_failures`,
    /// `crashes`, `problems`, `prefixes`).
    GadgetStatusChanged,
}

/// One shortcut to register with the OS.
pub struct ShortcutRegistration {
    /// Where the combo is stored. The host reports a refusal by this
    /// key.
    pub settings_key: String,
    pub shortcut: Shortcut,
    /// What a key-down of the shortcut does. The binary that registers
    /// the shortcut calls it on its own thread of choice.
    pub on_press: Arc<dyn Fn() + Send + Sync>,
}

/// How long an open waits for the system: until `deadline`, or until
/// `cancel` is set, whichever comes first. The default waits as long as
/// the open takes. A gadget's open gets the ceiling of its call and the
/// call's abort flag.
#[derive(Clone, Debug, Default)]
pub struct OpenLimit {
    pub deadline: Option<Instant>,
    pub cancel: Option<Arc<AtomicBool>>,
}

/// How long an open that Torchsnap makes for itself, from a window or a
/// built-in gadget, waits for the system, so that an open that does not
/// return holds its thread no longer than this. The cut ends only the
/// wait: what the system already started may still open.
pub const OPEN_WAIT: Duration = Duration::from_secs(30);

impl OpenLimit {
    /// No limit: the open waits as long as the system takes.
    pub fn none() -> Self {
        Self::default()
    }

    /// Waits at most `wait` from now, and nothing cancels it.
    pub fn within(wait: Duration) -> Self {
        Self {
            deadline: Some(Instant::now() + wait),
            cancel: None,
        }
    }
}

pub trait HostServices: Send + Sync + 'static {
    // -------------------------------------------------------
    // Directories
    // -------------------------------------------------------

    fn home_dir(&self) -> Result<PathBuf, HostError>;
    fn config_dir(&self) -> Result<PathBuf, HostError>;
    fn data_dir(&self) -> Result<PathBuf, HostError>;
    /// Where the app keeps its own data (`settings.json`, databases,
    /// user gadgets, the control socket).
    fn app_data_dir(&self) -> Result<PathBuf, HostError>;
    fn app_cache_dir(&self) -> Result<PathBuf, HostError>;
    /// Where bundled resources (the shipped gadgets) live; `None` when
    /// the program runs outside a bundle.
    fn resource_dir(&self) -> Option<PathBuf>;

    // -------------------------------------------------------
    // Opening things and the clipboard
    // -------------------------------------------------------

    /// The opens wait for the system until `limit` is reached, then stop
    /// waiting and fail.
    fn open_url(&self, url: &str, limit: &OpenLimit) -> Result<(), HostError>;
    fn open_path(&self, path: &str, limit: &OpenLimit) -> Result<(), HostError>;
    fn reveal_path(&self, path: &str, limit: &OpenLimit) -> Result<(), HostError>;
    fn write_clipboard(&self, text: &str) -> Result<(), HostError>;

    // -------------------------------------------------------
    // Windows and the launcher
    // -------------------------------------------------------

    fn quit(&self);

    /// Show Settings, at the section of `gadget_id` when given.
    fn show_settings(&self, gadget_id: Option<&str>);

    fn show_devtools(&self);

    /// The launcher's global shortcut was pressed.
    fn on_launcher_shortcut(&self);

    /// Show the launcher on the view `request` names of a gadget, with the
    /// request's argument and query.
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        request: crate::commands::types::ViewRequest,
    );

    // -------------------------------------------------------
    // Global shortcuts and events
    // -------------------------------------------------------

    /// Make exactly `registrations` the registered global shortcuts:
    /// drop the earlier ones, register these one by one. Returns the
    /// settings key and the error for each shortcut the OS refused, so
    /// that one refused combo costs only itself.
    ///
    /// `Err` means the host could not carry the request out, for example
    /// because the thread that registers did not answer in time. The
    /// outcome is unknown: the host may or may not have applied the
    /// registrations.
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> Result<BTreeMap<String, SharedError>, HostError>;

    fn emit(&self, event: HostEvent);

    // -------------------------------------------------------
    // User interaction
    // -------------------------------------------------------

    /// The user interaction a press of a gadget's global shortcut is. The
    /// host numbers every interaction with the launcher, and the press
    /// counts as one. The stamp rides on the call the gadget runs for the
    /// press and on the requests it starts, so a request that finishes
    /// within [`UserStamp::LIFETIME`] may still dismiss the launcher. `None`
    /// when the host keeps no count.
    fn interaction_stamp(&self) -> Option<UserStamp>;

    /// Effects a gadget's background call asked for and the core let
    /// through: `dismiss`, `show-message`. `stamp` is the interaction the
    /// call descends from, `None` once it is older than
    /// [`UserStamp::LIFETIME`] or when there never was one. The host acts
    /// on an effect only while the launcher is on screen, and on a
    /// `dismiss` only while no later interaction happened. May be called
    /// from any thread.
    fn apply_gadget_effects(
        &self,
        gadget_id: &str,
        stamp: Option<UserStamp>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    );
}

#[cfg(test)]
mod error_tests {
    use std::io;

    use crate::error::{Chain, find_source};

    use super::*;

    fn denied() -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, "operation not permitted")
    }

    #[test]
    fn a_missing_directory_names_which_one_and_keeps_the_cause() {
        let error = HostError::Directory {
            which: "app data",
            source: Box::new(denied()),
        };

        assert_eq!(
            Chain(&error).to_string(),
            "the host cannot provide the app data directory: operation not permitted"
        );
        let cause = find_source::<io::Error>(&error).expect("the io error is the source");
        assert_eq!(cause.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn an_os_action_names_itself_and_keeps_the_cause_findable() {
        let cases = [
            (HostError::OpenUrl(Box::new(denied())), "open the URL"),
            (HostError::OpenPath(Box::new(denied())), "open the path"),
            (HostError::RevealPath(Box::new(denied())), "reveal the path"),
            (
                HostError::Clipboard(Box::new(denied())),
                "write to the clipboard",
            ),
        ];

        for (error, words) in cases {
            assert_eq!(
                Chain(&error).to_string(),
                format!("{words}: operation not permitted")
            );
            assert!(find_source::<io::Error>(&error).is_some(), "{words}");
        }
    }

    #[test]
    fn the_cause_comes_out_without_the_variant() {
        let error = HostError::RevealPath(Box::new(denied()));

        let cause = error.into_cause();

        assert_eq!(cause.to_string(), "operation not permitted");
    }

    #[test]
    fn what_the_host_reported_leaves_out_the_variants_words() {
        #[derive(Debug, thiserror::Error)]
        #[error("open failed")]
        struct OpenFailed(#[source] io::Error);

        let error = HostError::OpenPath(Box::new(OpenFailed(denied())));

        assert_eq!(error.reported(), "open failed: operation not permitted");
    }
}

// =========================================================
// Test double
// =========================================================

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Mutex;

    use super::*;

    /// A registered shortcut: its settings key and what its press does.
    pub(crate) type Registered = (String, Arc<dyn Fn() + Send + Sync>);

    /// Records every call and answers directory requests with paths
    /// under `root`.
    pub(crate) struct RecordingHost {
        root: PathBuf,
        pub calls: Mutex<Vec<String>>,
        /// Wakes `wait_for_call` on each recorded call.
        calls_changed: std::sync::Condvar,
        /// Makes every `open_url` fail with this message.
        pub open_url_error: Mutex<Option<String>>,
        pub clipboard: Mutex<Vec<String>>,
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
    }

    pub(crate) type RegisterScript = Arc<dyn Fn(usize) -> RegisterBehaviour + Send + Sync>;

    /// What one `register_shortcuts` call does.
    pub(crate) enum RegisterBehaviour {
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
        pub(crate) fn rooted_at(root: impl Into<PathBuf>) -> Self {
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

        pub(crate) fn record(&self, call: impl Into<String>) {
            self.calls.lock().expect("not poisoned").push(call.into());
            self.calls_changed.notify_all();
        }

        /// Wait until `call` is recorded, for a call made on another
        /// thread. `false` when it was not within `timeout`.
        pub(crate) fn wait_for_call(&self, call: &str, timeout: std::time::Duration) -> bool {
            let calls = self.calls.lock().expect("not poisoned");
            let (_calls, waited) = self
                .calls_changed
                .wait_timeout_while(calls, timeout, |calls| {
                    !calls.iter().any(|made| made == call)
                })
                .expect("not poisoned");
            !waited.timed_out()
        }

        pub(crate) fn calls(&self) -> Vec<String> {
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
        fn write_clipboard(&self, text: &str) -> Result<(), HostError> {
            if let Some(error) = self.clipboard_error.lock().expect("not poisoned").clone() {
                return Err(HostError::Clipboard(error.into()));
            }
            self.clipboard
                .lock()
                .expect("not poisoned")
                .push(text.to_string());
            Ok(())
        }
        fn quit(&self) {
            self.record("quit");
        }
        fn show_settings(&self, gadget_id: Option<&str>) {
            self.record(format!("show_settings {gadget_id:?}"));
        }
        fn show_devtools(&self) {
            self.record("show_devtools");
        }
        fn on_launcher_shortcut(&self) {
            self.record("on_launcher_shortcut");
        }
        fn show_launcher_with_gadget_view(
            &self,
            gadget_id: &str,
            request: crate::commands::types::ViewRequest,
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
                        rejected
                            .insert(registration.settings_key, SharedError::msg(reason.clone()));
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
            gadget_id: &str,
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
}
