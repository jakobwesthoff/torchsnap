// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The macOS implementations. A service without one yet is wired to
//! [`Unsupported`](crate::unsupported::Unsupported); the TODO next to it
//! names the package that implements it.

pub mod activation;
pub mod alerts;
pub mod app_discovery;
pub mod appearance;
pub(crate) mod apple_script;
pub mod application_lookup;
pub mod bundle;
pub mod clipboard_origin;
pub mod dark_mode;
pub mod disc_drive;
pub mod downloads;
pub mod hotkeys;
pub mod icons;
pub mod key_capture;
pub mod launch;
pub mod login_item;
pub mod opener;
pub mod overlay;
pub mod screen_saver;
pub mod screens;
pub mod system;
pub mod system_settings;
pub mod trash;
pub mod tray;
pub mod user_session;
pub mod window;

use std::rc::Rc;
use std::sync::Arc;

use objc2::MainThreadMarker;

use crate::clipboard_backend::Backend;
use crate::{
    Features, InstallLayout, MainThreadPlatform, Platform, PlatformError, PlatformResult,
    PlatformSinks, ResourceLookup,
};

/// Whether the calling thread is AppKit's main thread, the one a
/// `MainThreadMarker` proves. Calls that block on the system assert that
/// they are not on it.
pub(crate) fn is_main_thread() -> bool {
    MainThreadMarker::new().is_some()
}

/// The `Send + Sync` services of macOS.
pub fn platform(sinks: &PlatformSinks) -> Platform {
    let system = Arc::new(system::MacSystemInfo);
    Platform {
        features: Features::ALL,
        opener: Arc::new(opener::MacOpener),
        clipboard: Arc::new(Backend(torchsnap_clipboard::MacClipboard::new())),
        clipboard_origin: Arc::new(clipboard_origin::MacClipboardOrigin),
        downloads: Arc::new(downloads::MacDownloads),
        login_item: Arc::new(login_item::MacLoginItem::for_current_process()),
        appearance: Arc::new(appearance::MacAppearance::new()),
        resources: Arc::new(ResourceLookup::for_process(InstallLayout::APP_BUNDLE)),
        single_instance: crate::unix::single_instance::attached(sinks),
        bundle: Arc::new(bundle::MacBundleInstaller::new()),
        app_discovery: Arc::new(app_discovery::MacAppDiscovery),
        app_launcher: Arc::new(launch::MacLaunch),
        system_settings: Arc::new(system_settings::MacSystemSettings::new(system.clone())),
        icons: Arc::new(icons::MacIcons),
        applications: Arc::new(application_lookup::MacApplicationLookup),
        system,
        session: Arc::new(user_session::MacUserSession),
        dark_mode: Arc::new(dark_mode::MacDarkMode),
        trash: Arc::new(trash::MacTrash),
        screen_saver: Arc::new(screen_saver::MacScreenSaver),
        disc_drive: Arc::new(disc_drive::MacDiscDrive),
    }
}

/// The main-thread services of macOS. Installs the process-wide hotkey
/// handler, so it is built once.
pub fn main_thread(sinks: &PlatformSinks) -> PlatformResult<MainThreadPlatform> {
    let mtm = MainThreadMarker::new().ok_or(PlatformError::NotMainThread {
        operation: "macos::main_thread",
    })?;
    Ok(MainThreadPlatform {
        screens: Rc::new(screens::MacScreens::new(mtm)),
        overlay: Rc::new(overlay::MacPanelOverlay::new(mtm)),
        activation: Rc::new(activation::MacAppActivation::new(mtm)),
        auxiliary_window: Rc::new(window::MacAuxiliaryWindow::new(mtm)),
        hotkeys: Rc::new(hotkeys::MacHotkeys::new(sinks.on_hotkey.clone())),
        tray: Rc::new(tray::MacTray::new(mtm, sinks.on_tray.clone())),
        key_capture: Rc::new(key_capture::MacKeyCapture::new(mtm)),
        alerts: Rc::new(alerts::MacAlerts::new(mtm)),
    })
}
