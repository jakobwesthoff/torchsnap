// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A recording fake of every platform service, one file per trait. All
//! services share one [`Fake`]: a test scripts its answers through
//! [`Fake::state`] and reads what the app did from [`Fake::calls`].

mod alerts;
mod app_discovery;
mod app_launcher;
mod appearance;
mod application_lookup;
mod bundle;
mod clipboard;
mod clipboard_origin;
mod dark_mode;
mod disc_drive;
mod downloads;
mod hotkeys;
mod icons;
mod key_capture;
mod login_item;
mod opener;
mod overlay;
mod resources;
mod screen_saver;
mod single_instance;
mod system;
mod system_settings;
mod trash;
mod tray;
mod user_session;
mod window;

pub use clipboard::ClipboardWrite;
pub use clipboard_origin::FAKE_OWN_WRITE_TYPE;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Display;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::{
    Alert, ContentOrigin, DiscoveredApp, DownloadOrigin, Features, HotKey, HotkeyBinding,
    IconImage, InstanceRole, KeyCode, MainThreadPlatform, OnChange, OverlayCreation, Platform,
    PlatformError, PlatformResult, Rect, Screen, SettingsPane, TrayMenuItem,
};

/// Builds the error a failing fake method returns.
pub struct ErrorFactory(pub Box<dyn Fn() -> PlatformError + Send>);

impl std::fmt::Debug for ErrorFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ErrorFactory")
    }
}

/// The callback `SystemAppearance::watch_reduce_motion` registered.
pub struct ReduceMotionWatcher(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for ReduceMotionWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReduceMotionWatcher")
    }
}

/// The callback `Clipboard::watch` got.
pub struct ClipboardWatcher(pub OnChange);

impl std::fmt::Debug for ClipboardWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClipboardWatcher")
    }
}

/// What the fake answers, and what the app left in it.
#[derive(Debug)]
pub struct FakeState {
    /// Every recorded call as `Trait::method` plus its arguments, in order.
    pub calls: Vec<String>,
    /// Operations (`Trait::method`) that fail instead of succeeding.
    pub failing: BTreeSet<&'static str>,
    /// What [`Fake::platform`] reports, copied when it is called, so a
    /// test sets it first.
    pub features: Features,
    pub screens: Vec<Screen>,
    pub cursor: (f64, f64),
    pub scale: f64,
    /// What `AppActivation::app_is_active` answers.
    pub app_active: bool,
    /// What `OverlayWindow::focus_loss_toggle_grace` answers.
    pub focus_loss_toggle_grace: Duration,
    /// Which overlay the fake is: a `Popup` placed on the work area of the
    /// cursor's screen, or a `Dialog` that the app sizes.
    pub overlay_creation: OverlayCreation,
    /// What a `Dialog` overlay answers as its work area instead of the
    /// display it is given.
    pub dialog_work_area: Option<Rect>,
    /// What `Clipboard::write` got last.
    pub clipboard: Option<ClipboardWrite>,
    /// The callback of the running `Clipboard::watch`, called by
    /// [`Fake::copy`].
    pub clipboard_watcher: Option<ClipboardWatcher>,
    pub login_enabled: bool,
    /// What `DarkMode::is_enabled` answers; `DarkMode::set_enabled`
    /// changes it.
    pub dark_mode: bool,
    pub reduce_motion: bool,
    /// Called by `Fake::set_reduce_motion`.
    pub reduce_motion_watcher: Option<ReduceMotionWatcher>,
    pub resource_dir: Option<PathBuf>,
    pub instance_role: InstanceRole,
    pub bundle_path: Option<PathBuf>,
    /// Folders that are mount points of read-only volumes: a bundle below
    /// one of them is on a read-only volume.
    pub read_only_volumes: Vec<PathBuf>,
    /// Folders that are mount points of disk images: a bundle below one of
    /// them is on a disk image.
    pub disk_image_volumes: Vec<PathBuf>,
    /// Folders the user may not change: a bundle below one of them is not
    /// writable.
    pub unwritable_folders: Vec<PathBuf>,
    /// Folders that are mount points of volumes without the atomic swap: a
    /// bundle below one of them is on such a volume.
    pub unswappable_volumes: Vec<PathBuf>,
    /// How to make the error the `BundleInstaller` methods return instead
    /// of succeeding, by operation (`BundleInstaller::install`). A
    /// factory, because an error holds its cause and cannot be cloned.
    pub bundle_errors: BTreeMap<&'static str, ErrorFactory>,
    pub apps: Vec<DiscoveredApp>,
    pub settings_panes: Vec<SettingsPane>,
    pub file_icons: HashMap<PathBuf, IconImage>,
    pub icon_theme: Option<String>,
    /// The path of each application by its bundle identifier.
    pub applications: HashMap<String, PathBuf>,
    /// What `ClipboardOrigin::current` answers.
    pub clipboard_origin: ContentOrigin,
    /// What `Downloads::origin` answers per file.
    pub download_origins: HashMap<PathBuf, DownloadOrigin>,
    pub locale: Option<String>,
    pub os_version: (u32, u32, u32),
    /// The bindings `Hotkeys::replace` accepted last.
    pub hotkeys: Vec<HotkeyBinding>,
    /// The set `Hotkeys::replace` got last, refused bindings included.
    /// `resume` judges it again.
    pub hotkeys_wanted: Vec<HotkeyBinding>,
    /// The bindings the last judgement refused, with the accelerator they
    /// had and the reason.
    pub hotkeys_refusals: BTreeMap<String, (HotKey, String)>,
    /// Keys `Hotkeys::replace` refuses, with the reason.
    pub refused_hotkeys: BTreeMap<String, String>,
    pub hotkeys_paused: bool,
    pub tray_menu: Vec<TrayMenuItem>,
    pub hidden_tray_items: BTreeSet<String>,
    /// Set by `Tray::show`.
    pub tray_id: Option<String>,
    pub capturing: bool,
    pub captured_key: Option<KeyCode>,
    /// What `KeyCapture::key_name` answers; a key not listed has no name.
    pub key_names: HashMap<KeyCode, &'static str>,
    /// Every alert `Alerts::show` was asked to show, in order.
    pub alerts: Vec<Alert>,
}

impl Default for FakeState {
    /// Every feature, as macOS has, one 1440x900 screen with a menu bar,
    /// the cursor in its middle, a Retina scale and a first instance.
    fn default() -> Self {
        let frame = Rect::new(0.0, 0.0, 1440.0, 900.0);
        Self {
            calls: Vec::new(),
            failing: BTreeSet::new(),
            features: Features::ALL,
            screens: vec![Screen {
                frame,
                work_area: Rect::new(0.0, 0.0, 1440.0, 875.0),
                scale: 2.0,
                display_id: 1,
            }],
            cursor: (720.0, 450.0),
            scale: 2.0,
            app_active: false,
            focus_loss_toggle_grace: Duration::ZERO,
            overlay_creation: OverlayCreation::Popup,
            dialog_work_area: None,
            clipboard: None,
            clipboard_watcher: None,
            login_enabled: false,
            dark_mode: false,
            reduce_motion: false,
            reduce_motion_watcher: None,
            resource_dir: None,
            instance_role: InstanceRole::Primary,
            bundle_path: None,
            read_only_volumes: Vec::new(),
            disk_image_volumes: Vec::new(),
            unwritable_folders: Vec::new(),
            unswappable_volumes: Vec::new(),
            bundle_errors: BTreeMap::new(),
            apps: Vec::new(),
            settings_panes: Vec::new(),
            file_icons: HashMap::new(),
            icon_theme: None,
            applications: HashMap::new(),
            clipboard_origin: ContentOrigin::default(),
            download_origins: HashMap::new(),
            locale: Some("en-US".to_owned()),
            os_version: (15, 0, 0),
            hotkeys: Vec::new(),
            hotkeys_wanted: Vec::new(),
            hotkeys_refusals: BTreeMap::new(),
            refused_hotkeys: BTreeMap::new(),
            hotkeys_paused: false,
            tray_menu: Vec::new(),
            hidden_tray_items: BTreeSet::new(),
            tray_id: None,
            capturing: false,
            captured_key: None,
            key_names: HashMap::new(),
            alerts: Vec::new(),
        }
    }
}

/// The recording fake. Clones share one state.
#[derive(Debug, Clone, Default)]
pub struct Fake {
    state: Arc<Mutex<FakeState>>,
}

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }

    /// The `Send + Sync` services, all backed by this fake.
    pub fn platform(&self) -> Platform {
        Platform {
            features: self.state().features,
            opener: Arc::new(self.clone()),
            clipboard: Arc::new(self.clone()),
            clipboard_origin: Arc::new(self.clone()),
            downloads: Arc::new(self.clone()),
            login_item: Arc::new(self.clone()),
            appearance: Arc::new(self.clone()),
            resources: Arc::new(self.clone()),
            single_instance: Arc::new(self.clone()),
            bundle: Arc::new(self.clone()),
            app_discovery: Arc::new(self.clone()),
            app_launcher: Arc::new(self.clone()),
            system_settings: Arc::new(self.clone()),
            icons: Arc::new(self.clone()),
            applications: Arc::new(self.clone()),
            system: Arc::new(self.clone()),
            session: Arc::new(self.clone()),
            dark_mode: Arc::new(self.clone()),
            trash: Arc::new(self.clone()),
            screen_saver: Arc::new(self.clone()),
            disc_drive: Arc::new(self.clone()),
        }
    }

    /// The main-thread services, all backed by this fake.
    pub fn main_thread(&self) -> MainThreadPlatform {
        MainThreadPlatform {
            screens: Rc::new(self.clone()),
            overlay: Rc::new(self.clone()),
            activation: Rc::new(self.clone()),
            auxiliary_window: Rc::new(self.clone()),
            hotkeys: Rc::new(self.clone()),
            tray: Rc::new(self.clone()),
            key_capture: Rc::new(self.clone()),
            alerts: Rc::new(self.clone()),
        }
    }

    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        // A test that panicked while holding the lock has failed already;
        // its state is still the best evidence for the next assertion.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }

    /// Makes `operation` (`Trait::method`) fail from now on.
    pub fn fail(&self, operation: &'static str) {
        self.state().failing.insert(operation);
    }

    /// Makes a `BundleInstaller` method return the error `make` builds,
    /// a new one for each call.
    pub fn fail_bundle(
        &self,
        operation: &'static str,
        make: impl Fn() -> PlatformError + Send + 'static,
    ) {
        self.state()
            .bundle_errors
            .insert(operation, ErrorFactory(Box::new(make)));
    }

    /// Records a call of a method that has no way to report a failure
    /// (`()` or a map of refusals). A failure set with `fail` still
    /// shows in the call log; the call itself carries on.
    fn record_infallible(&self, operation: &'static str, detail: impl Display) {
        #[expect(
            clippy::unused_result_ok,
            reason = "the method cannot report an injected failure; the call log has it"
        )]
        self.record(operation, detail).ok();
    }

    fn record(&self, operation: &'static str, detail: impl Display) -> PlatformResult<()> {
        let mut state = self.state();
        let detail = detail.to_string();
        state.calls.push(if detail.is_empty() {
            operation.to_owned()
        } else {
            format!("{operation} {detail}")
        });
        if state.failing.contains(operation) {
            return Err(PlatformError::failed(operation, "set to fail by the test"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
