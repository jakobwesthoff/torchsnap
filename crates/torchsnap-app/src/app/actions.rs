// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `app` actions: Quit, CloseWindow, Minimize, OpenLauncher,
//! OpenSettings, ShowAbout, OpenConsole, CheckForUpdates, HideApp,
//! HideOthers, ShowAll.
//!
//! They are global actions, so they work from any window, from the tray,
//! from the menu bar and from the Dock menu. The keys that trigger them
//! are in `keymap`.

use gpui::{App, actions};

use crate::app::app_state;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};

actions!(
    app,
    [
        /// Ends the process after the host shut its gadgets down.
        Quit,
        /// Closes the active window, unless it refuses.
        CloseWindow,
        /// Minimizes the active window.
        Minimize,
        /// Shows the launcher, as a click on the Dock icon does.
        OpenLauncher,
        OpenSettings,
        /// Opens Settings on the General page, which has the About
        /// section and the build line.
        ShowAbout,
        OpenConsole,
        CheckForUpdates,
        /// Hides the app. Acts only while the app shows in the Dock.
        HideApp,
        /// Hides the other apps. Acts only while the app shows in the Dock.
        HideOthers,
        /// Shows the apps `HideOthers` hid. Acts only while the app shows
        /// in the Dock.
        ShowAll,
    ]
);

/// Registers the handler of every `app` action.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| app_state::quit(cx));
    // A key press runs these handlers while the window that received it is
    // being updated, and the registry cannot read or close a window in that
    // state. Running them after the dispatch finished lets it.
    cx.on_action(|_: &CloseWindow, cx| cx.defer(close_active_window));
    cx.on_action(|_: &Minimize, cx| cx.defer(minimize_active_window));
    cx.on_action(|_: &OpenLauncher, cx| cx.defer(show_launcher));
    cx.on_action(|_: &ShowAbout, cx| {
        // `open` logs a failure itself.
        torchsnap_base::best_effort::discard(
            registry::open(
                OpenRequest::Settings {
                    section: Some("general".to_owned()),
                },
                cx,
            ),
            "open logs its own failure",
        );
    });
    // The keys of these three stay bound while the menu bar is gone, so the
    // handlers refuse instead.
    cx.on_action(|_: &HideApp, cx| {
        if crate::app::dock::menu_actions_enabled(cx) {
            cx.hide();
        }
    });
    cx.on_action(|_: &HideOthers, cx| {
        if crate::app::dock::menu_actions_enabled(cx) {
            cx.hide_other_apps();
        }
    });
    cx.on_action(|_: &ShowAll, cx| {
        if crate::app::dock::menu_actions_enabled(cx) {
            cx.unhide_other_apps();
        }
    });
    cx.on_action(|_: &OpenSettings, cx| {
        // `open` logs a failure itself.
        torchsnap_base::best_effort::discard(
            registry::open(OpenRequest::Settings { section: None }, cx),
            "open logs its own failure",
        );
    });
    cx.on_action(|_: &OpenConsole, cx| {
        torchsnap_base::best_effort::discard(
            registry::open(OpenRequest::Console, cx),
            "open logs its own failure",
        );
    });
    cx.on_action(|_: &CheckForUpdates, cx| crate::app::update::check_for_updates(cx));
}

/// Shows the launcher when it is registered. A Dock click, the Dock menu
/// and the menu bar all end here.
pub fn show_launcher(cx: &mut App) {
    if let Some(launcher) = registry::launcher_control(cx) {
        (launcher.show)(cx);
    }
}

/// Closes the active window through the registry, which asks its
/// `may_close`. The launcher dismisses instead, which also resets its
/// query. A window the registry does not know is left alone.
pub fn close_active_window(cx: &mut App) {
    match registry::active_window(cx) {
        Some(WindowId::Launcher) => {
            if let Some(control) = registry::launcher_control(cx) {
                (control.dismiss)(cx);
            }
        }
        Some(id) => {
            registry::close(id, cx);
        }
        None => {}
    }
}

pub fn minimize_active_window(cx: &mut App) {
    if let Some(id) = registry::active_window(cx) {
        registry::minimize(id, cx);
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
