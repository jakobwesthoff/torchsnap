// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `HostServices` for core: directories, the platform's opener and
//! clipboard, the launcher shortcut and the gadgets' global shortcuts.
//!
//! The platform's `Hotkeys` reports presses by id only. The id to handler
//! map lives here in [`HotkeyHandlers`], which the press sink and this
//! adapter share.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::host::{HostEvent, HostServices, ShortcutRegistration};
use torchsnap_platform::{HotkeyBinding, HotkeyId, MainThreadPlatform, Platform};

use crate::bridge::main_thread::MainThread;
use crate::shell::registry;

/// What each registered hotkey does when pressed.
#[derive(Default)]
pub struct HotkeyHandlers {
    handlers: Mutex<HashMap<HotkeyId, Arc<dyn Fn() + Send + Sync>>>,
}

impl HotkeyHandlers {
    /// Runs the handler of `id`, if one is registered.
    ///
    /// TODO: run it on core's blocking pool, so a gadget's handler never
    /// runs core code on the main thread (F6).
    pub fn press(&self, id: HotkeyId) {
        let handler = self.lock().get(&id).cloned();
        if let Some(handler) = handler {
            handler();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<HotkeyId, Arc<dyn Fn() + Send + Sync>>> {
        // A handler that panicked while the map was locked cannot leave it
        // half-written: inserts and clears are single calls.
        self.handlers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct GpuiHostServices {
    dirs: AppDirs,
    resource_dir: Option<PathBuf>,
    main_thread: MainThread,
    platform: Platform,
    hotkeys: Arc<HotkeyHandlers>,
}

impl GpuiHostServices {
    pub fn new(
        dirs: AppDirs,
        resource_dir: Option<PathBuf>,
        main_thread: MainThread,
        platform: Platform,
        hotkeys: Arc<HotkeyHandlers>,
    ) -> Self {
        Self {
            dirs,
            resource_dir,
            main_thread,
            platform,
            hotkeys,
        }
    }
}

/// Registers `registrations` with the platform and remembers their
/// handlers. Runs on the main thread.
fn replace_hotkeys(
    platform: Option<MainThreadPlatform>,
    handlers: &HotkeyHandlers,
    registrations: Vec<ShortcutRegistration>,
) -> BTreeMap<String, String> {
    let Some(platform) = platform else {
        return registrations
            .into_iter()
            .map(|registration| {
                (
                    registration.settings_key,
                    "no main-thread platform services".to_owned(),
                )
            })
            .collect();
    };
    let mut map = handlers.lock();
    map.clear();
    let bindings = registrations
        .into_iter()
        .map(|registration| {
            map.insert(registration.shortcut.id(), registration.on_press);
            HotkeyBinding {
                key: registration.settings_key,
                accelerator: registration.shortcut,
            }
        })
        .collect();
    drop(map);
    platform.hotkeys.replace(bindings)
}

impl HostServices for GpuiHostServices {
    fn home_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.home_dir.clone())
    }
    fn config_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.config_dir.clone())
    }
    fn data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.data_dir.clone())
    }
    fn app_data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.app_data_dir.clone())
    }
    fn app_cache_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.app_cache_dir.clone())
    }
    fn resource_dir(&self) -> Option<PathBuf> {
        self.resource_dir.clone()
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        self.platform
            .opener
            .open_url(url)
            .map_err(|error| error.to_string())
    }
    fn open_path(&self, path: &str) -> Result<(), String> {
        self.platform
            .opener
            .open_path(Path::new(path))
            .map_err(|error| error.to_string())
    }
    fn reveal_path(&self, path: &str) -> Result<(), String> {
        self.platform
            .opener
            .reveal_path(Path::new(path))
            .map_err(|error| error.to_string())
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.platform
            .clipboard
            .write_text(text)
            .map_err(|error| error.to_string())
    }

    fn quit(&self) {
        self.main_thread.post(crate::app_state::quit);
    }

    // TODO: open the settings, console and gadget-view windows through
    // `registry::open` once they exist (F6, S1, WC).
    fn show_settings(&self, gadget_id: Option<&str>) {
        log::warn!("settings window requested ({gadget_id:?}), not available");
    }
    fn show_devtools(&self) {
        log::warn!("developer tools requested, not available");
    }
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        view: &str,
        _data: Option<serde_json::Value>,
    ) {
        log::warn!("gadget view {gadget_id}/{view} requested, not available");
    }

    fn on_launcher_shortcut(&self) {
        self.main_thread.post(|cx| {
            if let Some(launcher) = registry::launcher_control(cx) {
                (launcher.toggle)(cx);
            }
        });
    }

    /// Core calls this on the main thread during start and from its
    /// tokio threads afterwards.
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> BTreeMap<String, String> {
        if torchsnap_platform::is_main_thread() {
            return replace_hotkeys(MainThreadPlatform::current(), &self.hotkeys, registrations);
        }
        let keys: Vec<String> = registrations
            .iter()
            .map(|registration| registration.settings_key.clone())
            .collect();
        let handlers = self.hotkeys.clone();
        self.main_thread
            .ask(move |_| replace_hotkeys(MainThreadPlatform::current(), &handlers, registrations))
            .unwrap_or_else(|error| {
                keys.into_iter()
                    .map(|key| (key, error.to_string()))
                    .collect()
            })
    }

    fn emit(&self, _event: HostEvent) {}
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use torchsnap_platform::HotKey;
    use torchsnap_platform::fake::Fake;

    use super::*;

    fn registration(
        key: &str,
        accelerator: &str,
        presses: &Arc<AtomicUsize>,
    ) -> ShortcutRegistration {
        let presses = presses.clone();
        ShortcutRegistration {
            settings_key: key.into(),
            shortcut: accelerator.parse::<HotKey>().expect("accelerator parses"),
            on_press: Arc::new(move || {
                presses.fetch_add(1, Ordering::Relaxed);
            }),
        }
    }

    #[test]
    fn a_press_runs_the_handler_of_its_hotkey_only() {
        let fake = Fake::new();
        let handlers = HotkeyHandlers::default();
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        let refused = replace_hotkeys(
            Some(fake.main_thread()),
            &handlers,
            vec![
                registration("gadget.a", "Alt+KeyA", &first),
                registration("gadget.b", "Alt+KeyB", &second),
            ],
        );
        assert!(refused.is_empty());
        let id = "Alt+KeyB".parse::<HotKey>().expect("parses").id();
        handlers.press(id);
        assert_eq!(first.load(Ordering::Relaxed), 0);
        assert_eq!(second.load(Ordering::Relaxed), 1);
        assert_eq!(fake.state().hotkeys.len(), 2);
    }

    #[test]
    fn a_replace_forgets_the_earlier_handlers() {
        let handlers = HotkeyHandlers::default();
        let presses = Arc::new(AtomicUsize::new(0));
        let fake = Fake::new();
        replace_hotkeys(
            Some(fake.main_thread()),
            &handlers,
            vec![registration("gadget.a", "Alt+KeyA", &presses)],
        );
        replace_hotkeys(Some(fake.main_thread()), &handlers, Vec::new());
        handlers.press("Alt+KeyA".parse::<HotKey>().expect("parses").id());
        assert_eq!(presses.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn without_main_thread_services_every_shortcut_is_refused() {
        let presses = Arc::new(AtomicUsize::new(0));
        let refused = replace_hotkeys(
            None,
            &HotkeyHandlers::default(),
            vec![registration("globalShortcut", "Alt+Space", &presses)],
        );
        assert_eq!(refused.keys().collect::<Vec<_>>(), ["globalShortcut"]);
    }
}
