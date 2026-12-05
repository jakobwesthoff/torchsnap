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

use crate::shortcuts::Shortcut;

/// An event the host announces to its UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEvent {
    /// The shortcut problems Settings shows changed
    /// (`GadgetHost::shortcut_problems`).
    ShortcutProblemsChanged,
    /// The gadgets that failed to start changed
    /// (`GadgetHost::enable_failures`).
    GadgetEnableFailuresChanged,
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

pub trait HostServices: Send + Sync + 'static {
    // -------------------------------------------------------
    // Directories
    // -------------------------------------------------------

    fn home_dir(&self) -> anyhow::Result<PathBuf>;
    fn config_dir(&self) -> anyhow::Result<PathBuf>;
    fn data_dir(&self) -> anyhow::Result<PathBuf>;
    /// Where the app keeps its own data (`settings.json`, databases,
    /// user gadgets, the control socket).
    fn app_data_dir(&self) -> anyhow::Result<PathBuf>;
    fn app_cache_dir(&self) -> anyhow::Result<PathBuf>;
    /// Where bundled resources (the shipped gadgets) live; `None` when
    /// the program runs outside a bundle.
    fn resource_dir(&self) -> Option<PathBuf>;

    // -------------------------------------------------------
    // Opening things and the clipboard
    // -------------------------------------------------------

    fn open_url(&self, url: &str) -> Result<(), String>;
    fn open_path(&self, path: &str) -> Result<(), String>;
    fn reveal_path(&self, path: &str) -> Result<(), String>;
    fn write_clipboard(&self, text: &str) -> Result<(), String>;

    // -------------------------------------------------------
    // Windows and the launcher
    // -------------------------------------------------------

    fn quit(&self);

    /// Show Settings, at the section of `gadget_id` when given.
    fn show_settings(&self, gadget_id: Option<&str>);

    fn show_devtools(&self);

    /// The launcher's global shortcut was pressed.
    fn on_launcher_shortcut(&self);

    /// Show the launcher on the custom view `view` of a gadget.
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        view: &str,
        data: Option<serde_json::Value>,
    );

    // -------------------------------------------------------
    // Global shortcuts and events
    // -------------------------------------------------------

    /// Make exactly `registrations` the registered global shortcuts:
    /// drop the earlier ones, register these one by one. Returns the
    /// settings key and the reason for each shortcut the OS refused, so
    /// that one refused combo costs only itself.
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> BTreeMap<String, String>;

    fn emit(&self, event: HostEvent);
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
        pub clipboard: Mutex<Vec<String>>,
        pub registrations: Mutex<Vec<Registered>>,
        /// Settings keys `register_shortcuts` refuses, with the reason.
        pub refuse: Mutex<BTreeMap<String, String>>,
        pub clipboard_error: Mutex<Option<String>>,
        /// Makes every directory request fail with this message, as a
        /// host whose profile directory cannot be resolved does.
        pub directory_error: Mutex<Option<String>>,
    }

    impl RecordingHost {
        pub(crate) fn rooted_at(root: impl Into<PathBuf>) -> Self {
            Self {
                root: root.into(),
                calls: Mutex::default(),
                clipboard: Mutex::default(),
                registrations: Mutex::default(),
                refuse: Mutex::default(),
                clipboard_error: Mutex::default(),
                directory_error: Mutex::default(),
            }
        }

        fn directory(&self, path: PathBuf) -> anyhow::Result<PathBuf> {
            match self.directory_error.lock().expect("not poisoned").clone() {
                Some(message) => Err(anyhow::anyhow!(message)),
                None => Ok(path),
            }
        }

        pub(crate) fn record(&self, call: impl Into<String>) {
            self.calls.lock().expect("not poisoned").push(call.into());
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("not poisoned").clone()
        }
    }

    impl HostServices for RecordingHost {
        fn home_dir(&self) -> anyhow::Result<PathBuf> {
            self.directory(self.root.join("home"))
        }
        fn config_dir(&self) -> anyhow::Result<PathBuf> {
            self.directory(self.root.join("config"))
        }
        fn data_dir(&self) -> anyhow::Result<PathBuf> {
            self.directory(self.root.join("data"))
        }
        fn app_data_dir(&self) -> anyhow::Result<PathBuf> {
            self.directory(self.root.join("data").join("app.torchsnap"))
        }
        fn app_cache_dir(&self) -> anyhow::Result<PathBuf> {
            self.directory(self.root.join("cache").join("app.torchsnap"))
        }
        fn resource_dir(&self) -> Option<PathBuf> {
            None
        }
        fn open_url(&self, url: &str) -> Result<(), String> {
            self.record(format!("open_url {url}"));
            Ok(())
        }
        fn open_path(&self, path: &str) -> Result<(), String> {
            self.record(format!("open_path {path}"));
            Ok(())
        }
        fn reveal_path(&self, path: &str) -> Result<(), String> {
            self.record(format!("reveal_path {path}"));
            Ok(())
        }
        fn write_clipboard(&self, text: &str) -> Result<(), String> {
            if let Some(error) = self.clipboard_error.lock().expect("not poisoned").clone() {
                return Err(error);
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
            view: &str,
            data: Option<serde_json::Value>,
        ) {
            self.record(format!("show_view {gadget_id} {view} {data:?}"));
        }
        fn register_shortcuts(
            &self,
            registrations: Vec<ShortcutRegistration>,
        ) -> BTreeMap<String, String> {
            let refuse = self.refuse.lock().expect("not poisoned").clone();
            let mut rejected = BTreeMap::new();
            let mut stored = self.registrations.lock().expect("not poisoned");
            stored.clear();
            for registration in registrations {
                match refuse.get(&registration.settings_key) {
                    Some(reason) => {
                        rejected.insert(registration.settings_key, reason.clone());
                    }
                    None => stored.push((registration.settings_key, registration.on_press)),
                }
            }
            rejected
        }
        fn emit(&self, event: HostEvent) {
            self.record(format!("emit {event:?}"));
        }
    }
}
