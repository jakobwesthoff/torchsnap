// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide handles every part of the app may read: the platform
//! services, the process-wide models and what runs at quit. `MainThread`
//! is a global of its own, since it exists before this state (the
//! `main_thread` and `platform` steps of the start).
//!
//! The quit path. GPUI gives async quit
//! hooks 200 ms and then cuts them, so [`shutdown`] runs synchronously in
//! the quit observer's body and blocks the main thread until it is done:
//! a gadget that takes long to disable delays the quit instead of losing
//! its data. The app leaves the screen first: every window closes and the
//! tray stops answering before the wait begins, so the user sees the app
//! gone and not one that hangs.

use std::time::Duration;

use gpui::{App, Entity, Global};
use torchsnap_base::error::Chain;
use torchsnap_platform::Platform;

use crate::app::tray;
use crate::bridge::main_thread::MainThread;
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::shell::registry;

/// Work to run once before the process quits.
pub type Shutdown = Box<dyn FnOnce()>;

/// The process-wide models.
#[derive(Clone)]
pub struct Models {
    pub settings: Entity<SettingsModel>,
    pub gadgets: Entity<GadgetsModel>,
    pub launcher_session: Entity<LauncherSession>,
}

pub struct AppState {
    pub platform: Platform,
    /// Core's shutdown: website metadata, gadgets, the control socket.
    pub on_quit: Option<Shutdown>,
    /// Set by the `models` step of the start.
    pub models: Option<Models>,
    shut_down: bool,
}

impl Global for AppState {}

impl AppState {
    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            on_quit: None,
            models: None,
            shut_down: false,
        }
    }
}

/// The process-wide models. Panics before the `models` step, when no window
/// can exist yet.
pub fn models(cx: &App) -> Models {
    cx.global::<AppState>()
        .models
        .clone()
        .expect("the models exist from the `models` step on")
}

/// Runs the shutdown once, from whichever quit comes first: the tray's or
/// the host's quit through [`quit`], or GPUI's own quit observer.
pub fn install_quit_hook(cx: &mut App) {
    cx.on_app_quit(|cx| {
        shutdown(cx);
        async {}
    })
    .detach();
}

/// How long the quit waits for a clipboard manager to take the content. In
/// the Linux test VMs it took 2 to 11 ms for a text and 309 ms for 20 MB.
const CLIPBOARD_HAND_OFF_LIMIT: Duration = Duration::from_secs(1);

/// Ends the process after the shutdown.
pub fn quit(cx: &mut App) {
    shutdown(cx);
    cx.quit();
}

/// Hides every window, deactivates the tray, stops the app's side of every
/// crossing, writes what the settings model still holds, shuts core down,
/// hands the clipboard over and gives the single-instance endpoint up. Runs
/// once; later calls do nothing.
pub fn shutdown(cx: &mut App) {
    // Before anything else, so a host call from a gadget that is shutting
    // down fails at once instead of waiting for a main thread that is
    // busy right here.
    if let Some(main_thread) = cx.try_global::<MainThread>() {
        main_thread.begin_closing();
    }
    if !cx.has_global::<AppState>() {
        return;
    }
    let state = cx.global_mut::<AppState>();
    if std::mem::replace(&mut state.shut_down, true) {
        return;
    }
    let settings = state.models.as_ref().map(|models| models.settings.clone());
    let on_quit = state.on_quit.take();

    // The wait below can last as long as a gadget may take to tear down, so
    // the app disappears first. The tray icon stays until the process ends
    // but does nothing.
    registry::force_close_all(cx);
    tray::deactivate(cx);

    if let Some(settings) = settings
        && let Err(error) = settings.update(cx, |settings, _| settings.flush_blocking())
    {
        log::error!(reason:% = error; "Could not save the last settings changes: {error}");
    }
    if let Some(on_quit) = on_quit {
        on_quit();
    }
    let platform = &cx.global::<AppState>().platform;
    platform.clipboard.hand_off(CLIPBOARD_HAND_OFF_LIMIT);
    if let Err(error) = platform.single_instance.release() {
        log::warn!(
            reason:% = Chain(&error); "Could not release the single-instance endpoint, which stays behind: {}",
            Chain(&error)
        );
    }
    // Last, so the records above reach the log file before the process ends.
    log::logger().flush();
}

#[cfg(test)]
#[path = "app_state_tests.rs"]
mod tests;
