// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host services of the Tauri app
//
// Implements the core's `HostServices` over the app's `AppHandle`:
// Tauri's path resolver, the opener, clipboard and global shortcut
// plugins, and the app's own window functions.
// =========================================================

use std::collections::BTreeMap;
use std::path::PathBuf;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

use crate::gadget_status::GADGET_ENABLE_FAILURES_CHANGED;
use crate::host::{HostEvent, HostServices, ShortcutRegistration};
use crate::shortcuts::SHORTCUT_PROBLEMS_CHANGED;

/// Frontend event that switches the launcher to a gadget's custom view.
const ACTIVATE_GADGET_EVENT: &str = "activate-gadget-custom-ui";

/// Payload of `ACTIVATE_GADGET_EVENT`.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ActivateGadgetPayload {
    gadget_id: String,
    view: String,
    data: Option<serde_json::Value>,
}

pub struct TauriHostServices {
    app: AppHandle,
}

impl TauriHostServices {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl HostServices for TauriHostServices {
    fn home_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.app.path().home_dir()?)
    }

    fn config_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.app.path().config_dir()?)
    }

    fn data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.app.path().data_dir()?)
    }

    fn app_data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.app.path().app_data_dir()?)
    }

    fn app_cache_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.app.path().app_cache_dir()?)
    }

    fn resource_dir(&self) -> Option<PathBuf> {
        self.app.path().resource_dir().ok()
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        self.app
            .opener()
            .open_url(url, None::<&str>)
            .map_err(|e| e.to_string())
    }

    fn open_path(&self, path: &str) -> Result<(), String> {
        self.app
            .opener()
            .open_path(path, None::<&str>)
            .map_err(|e| e.to_string())
    }

    fn reveal_path(&self, path: &str) -> Result<(), String> {
        self.app
            .opener()
            .reveal_item_in_dir(path)
            .map_err(|e| e.to_string())
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.app
            .clipboard()
            .write_text(text)
            .map_err(|e| e.to_string())
    }

    fn quit(&self) {
        self.app.exit(0);
    }

    fn show_settings(&self, gadget_id: Option<&str>) {
        match gadget_id {
            Some(gadget_id) => crate::show_settings_window_at(&self.app, gadget_id),
            None => crate::show_settings_window(&self.app),
        }
    }

    fn show_devtools(&self) {
        crate::show_devtools_window(&self.app);
    }

    fn on_launcher_shortcut(&self) {
        // On the welcome's last step the shortcut finishes the
        // welcome, which opens the launcher already.
        if !crate::welcome::launcher_shortcut_pressed(&self.app) {
            crate::toggle_launcher_window(&self.app);
        }
    }

    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        view: &str,
        data: Option<serde_json::Value>,
    ) {
        let app = &self.app;
        let Some(layout) = app.state::<crate::LauncherLayoutState>().get().copied() else {
            eprintln!("shortcut: launcher layout not yet received, ignoring");
            return;
        };
        crate::position_launcher_on_cursor_monitor(app, &layout);

        if let Err(e) = crate::show_launcher(app) {
            eprintln!("shortcut: failed to show launcher: {e:#}");
            return;
        }

        let payload = ActivateGadgetPayload {
            gadget_id: gadget_id.to_string(),
            view: view.to_string(),
            data,
        };
        if let Err(e) = app.emit(ACTIVATE_GADGET_EVENT, payload) {
            eprintln!("shortcut: failed to emit {ACTIVATE_GADGET_EVENT}: {e:#}");
        }
    }

    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> BTreeMap<String, String> {
        // Unregistering everything first is the only safe way to
        // register again with tauri-plugin-global-shortcut.
        let _ = self.app.global_shortcut().unregister_all();

        // One registration per shortcut, so a combo the OS refuses
        // (another app holds it, or the system reserves it) loses only
        // itself.
        let mut rejected = BTreeMap::new();
        for ShortcutRegistration {
            settings_key,
            shortcut,
            on_press,
        } in registrations
        {
            let registered =
                self.app
                    .global_shortcut()
                    .on_shortcut(shortcut, move |_app, _shortcut, event| {
                        if event.state == ShortcutState::Pressed {
                            on_press();
                        }
                    });
            if let Err(e) = registered {
                rejected.insert(settings_key, e.to_string());
            }
        }
        rejected
    }

    fn emit(&self, event: HostEvent) {
        let name = match event {
            HostEvent::ShortcutProblemsChanged => SHORTCUT_PROBLEMS_CHANGED,
            HostEvent::GadgetEnableFailuresChanged => GADGET_ENABLE_FAILURES_CHANGED,
        };
        if let Err(e) = self.app.emit(name, ()) {
            eprintln!("host: failed to emit {name}: {e}");
        }
    }
}
