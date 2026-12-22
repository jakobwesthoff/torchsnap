// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Linux implementations. A service without one yet is the
//! [`Unsupported`](crate::unsupported::Unsupported) one of
//! [`Platform::unsupported`] and [`MainThreadPlatform::unsupported`].

mod clipboard;
mod entries;
mod icon_theme;
mod icons;
mod launch;
mod opener;
mod overlay;
mod session;
mod tray;
mod window;
mod x11_overlay;

use std::rc::Rc;
use std::sync::Arc;

use crate::{
    AppLauncher, InstallLayout, MainThreadPlatform, Platform, PlatformSinks, ResourceLookup,
};

pub use session::{DisplayServer, LinuxSession};

/// The Linux services, chosen once from `session`. The only place that
/// chooses a Linux implementation.
pub fn build(session: &LinuxSession, sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    let none = Platform::unsupported();
    let app_launcher: Arc<dyn AppLauncher> = match launch::GioLaunch::from_session(session) {
        Some(gio) => Arc::new(gio),
        None => none.app_launcher.clone(),
    };
    let entries = entries::DesktopEntries::from_session(session);
    let platform = Platform {
        clipboard: clipboard::from_session(session).unwrap_or_else(|| none.clipboard.clone()),
        app_discovery: Arc::new(entries::apps::DesktopApps::new(entries.clone())),
        system_settings: Arc::new(entries::panes::DesktopPanes::new(
            entries,
            app_launcher.clone(),
        )),
        app_launcher,
        icons: Arc::new(icons::XdgIcons::new(icon_theme::spawn(session))),
        opener: Arc::new(opener::XdgOpener::from_session(session)),
        resources: Arc::new(ResourceLookup::for_process(InstallLayout::UNIX_PREFIX)),
        single_instance: crate::unix::single_instance::attached(sinks),
        ..none
    };
    let mut main_thread = MainThreadPlatform::unsupported();
    main_thread.auxiliary_window = Rc::new(window::LinuxAuxiliaryWindow);
    main_thread.tray = Rc::new(tray::LinuxTray);
    if let Some(x11) = x11_overlay::X11Overlay::from_session(session) {
        main_thread.overlay = Rc::new(x11);
    } else if let Some(dialog) = overlay::DialogOverlay::from_session(session) {
        main_thread.overlay = Rc::new(dialog);
    }
    (platform, main_thread)
}

#[cfg(test)]
mod tests;
