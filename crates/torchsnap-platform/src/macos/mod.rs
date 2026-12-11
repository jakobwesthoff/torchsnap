// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The macOS implementations. A service without one yet is wired to
//! [`Unsupported`]; the TODO next to it
//! names the package that implements it.

pub mod alerts;
pub mod app_discovery;
pub mod appearance;
pub mod application_lookup;
pub mod bundle;
pub mod clipboard;
pub mod hotkeys;
pub mod icons;
pub mod key_capture;
pub mod login_item;
pub mod opener;
pub mod scripts;
pub mod settings_discovery;
pub mod single_instance;
pub mod system;
pub mod tray;
pub mod window;

use std::rc::Rc;
use std::sync::Arc;

use objc2::MainThreadMarker;

use crate::unsupported::Unsupported;
use crate::{
    InstallLayout, MainThreadPlatform, Platform, PlatformError, PlatformResult, PlatformSinks,
    ResourceLookup,
};

/// Whether the calling thread is AppKit's main thread, the one a
/// `MainThreadMarker` proves. Calls that block on the system assert that
/// they are not on it.
pub(crate) fn is_main_thread() -> bool {
    MainThreadMarker::new().is_some()
}

/// The `Send + Sync` services of macOS.
pub fn platform(sinks: &PlatformSinks) -> Platform {
    let unsupported = Arc::new(Unsupported);
    let system = Arc::new(system::MacSystemInfo);
    Platform {
        opener: Arc::new(opener::MacOpener),
        clipboard: Arc::new(clipboard::MacClipboard),
        login_item: Arc::new(login_item::MacLoginItem::for_current_process()),
        appearance: Arc::new(appearance::MacAppearance::new()),
        resources: Arc::new(ResourceLookup::for_process(InstallLayout::APP_BUNDLE)),
        single_instance: attached_single_instance(sinks, &unsupported),
        bundle: Arc::new(bundle::MacBundleInstaller::new()),
        app_discovery: Arc::new(app_discovery::MacAppDiscovery),
        settings_discovery: Arc::new(settings_discovery::MacSettingsDiscovery::new(
            system.clone(),
        )),
        icons: Arc::new(icons::MacIcons),
        applications: Arc::new(application_lookup::MacApplicationLookup),
        scripts: Arc::new(scripts::MacScripts),
        system,
    }
}

/// The process's single-instance service with `sinks.on_launch` attached,
/// which also delivers the launches the guard buffered before this point.
/// Without an endpoint the service refuses its calls.
fn attached_single_instance(
    sinks: &PlatformSinks,
    unsupported: &Arc<Unsupported>,
) -> Arc<dyn crate::SingleInstance> {
    match single_instance::process_instance() {
        Ok(instance) => {
            instance.attach(sinks.on_launch.clone());
            instance
        }
        Err(error) => {
            log::error!("{:#}", anyhow::Error::new(error));
            unsupported.clone()
        }
    }
}

/// The main-thread services of macOS. Installs the process-wide hotkey
/// handler, so it is built once.
pub fn main_thread(sinks: &PlatformSinks) -> PlatformResult<MainThreadPlatform> {
    let mtm = MainThreadMarker::new().ok_or(PlatformError::NotMainThread {
        operation: "macos::main_thread",
    })?;
    Ok(MainThreadPlatform {
        window: Rc::new(window::MacWindow::new(mtm)),
        hotkeys: Rc::new(hotkeys::MacHotkeys::new(sinks.on_hotkey.clone())),
        tray: Rc::new(tray::MacTray::new(mtm, sinks.on_tray.clone())),
        key_capture: Rc::new(key_capture::MacKeyCapture::new(mtm)),
        alerts: Rc::new(alerts::MacAlerts::new(mtm)),
    })
}
