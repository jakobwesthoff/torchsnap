// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Linux implementations. A service without one yet is the
//! [`Unsupported`](crate::unsupported::Unsupported) one of
//! [`Platform::unsupported`] and [`MainThreadPlatform::unsupported`].

mod application_lookup;
mod clipboard;
mod entries;
mod icon_theme;
mod icons;
mod launch;
mod opener;
mod overlay;
mod session;
mod system_actions;
mod tray;
mod window;
mod x11_overlay;

use std::rc::Rc;
use std::sync::Arc;

use crate::{
    AppLauncher, InstallLayout, MainThreadPlatform, Platform, PlatformSinks, ResourceLookup,
};

pub use session::{DisplayServer, LinuxSession, LogindOffers};

/// The Linux services, chosen once from `session`. The only place that
/// chooses a Linux implementation.
pub fn build(session: &LinuxSession, sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    let none = Platform::unsupported();
    let app_launcher: Arc<dyn AppLauncher> = match launch::GioLaunch::from_session(session) {
        Some(gio) => Arc::new(gio),
        None => none.app_launcher.clone(),
    };
    let entries = entries::DesktopEntries::from_session(session);
    let system_calls = system_calls(session);
    let mut features = none.features;
    system_calls.turn_on(&mut features);
    let system_actions = Arc::new(system_actions::LinuxSystemActions {
        session_bus: session.session_bus.clone(),
        calls: system_calls,
    });
    let platform = Platform {
        features,
        session: system_actions.clone(),
        dark_mode: system_actions.clone(),
        trash: system_actions.clone(),
        screen_saver: system_actions.clone(),
        disc_drive: system_actions,
        clipboard: clipboard::from_session(session).unwrap_or_else(|| none.clipboard.clone()),
        app_discovery: Arc::new(entries::apps::DesktopApps::new(entries.clone())),
        system_settings: Arc::new(entries::panes::DesktopPanes::new(
            entries,
            app_launcher.clone(),
        )),
        app_launcher,
        applications: Arc::new(application_lookup::DesktopFileLookup::new(
            session.application_folders.clone(),
        )),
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

/// Picks the call of each system command: the first way of `session` that
/// exists for it.
fn system_calls(session: &LinuxSession) -> system_actions::SystemCalls {
    use system_actions::{
        DarkModeWay, SystemCalls, desktop_screen_saver::DesktopScreenSaver, eject::Eject,
        gio_trash::GioTrash, gnome_color_scheme::GnomeColorScheme,
        gnome_session::GnomeSessionManager, ktrash::Ktrash, logind::Logind,
        plasma_dark_mode::PlasmaDarkMode, plasma_screen_saver::PlasmaScreenSaver,
        plasma_shutdown::PlasmaShutdown, xfce_session::XfceSessionManager, xflock::Xflock,
    };

    let logind = Logind::from_session(session);
    // A session manager comes before logind, whose restart and shut down
    // lose unsaved work without a question.
    let end = GnomeSessionManager::from_session(session)
        .map(|way| way.session_end())
        .or_else(|| PlasmaShutdown::from_session(session).map(|way| way.session_end()))
        .or_else(|| XfceSessionManager::from_session(session).map(|way| way.session_end()))
        .or_else(|| logind.as_ref().map(Logind::session_end))
        .unwrap_or_default();
    SystemCalls {
        lock_screen: Xflock::from_session(session)
            .map(|way| way.lock_call())
            .or_else(|| logind.as_ref().map(Logind::lock_call)),
        sleep: logind.as_ref().and_then(Logind::sleep_call),
        restart: end.restart,
        shut_down: end.shut_down,
        log_out: end.log_out,
        dark_mode: GnomeColorScheme::from_session(session)
            .map(DarkModeWay::Gnome)
            .or_else(|| PlasmaDarkMode::from_session(session).map(DarkModeWay::Plasma)),
        // Plasma's tool comes first: `gio` is installed there too and fails.
        empty_trash: Ktrash::from_session(session)
            .map(|way| way.empty_call())
            .or_else(|| GioTrash::from_session(session).map(|way| way.empty_call())),
        screen_saver: DesktopScreenSaver::from_session(session)
            .map(|way| way.start_call())
            .or_else(|| PlasmaScreenSaver::from_session(session).map(|way| way.start_call())),
        eject_disc: Eject::from_session(session).map(Eject::eject_call),
    }
}

#[cfg(test)]
mod system_calls_tests;

#[cfg(test)]
mod tests;
