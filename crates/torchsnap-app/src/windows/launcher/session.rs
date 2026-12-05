// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's life outside its view: the one window, showing and
//! hiding it and the query kept while it is hidden. The mascot prepared
//! for the next show is `mascot_lifecycle`'s.
//!
//! The window exists only while shown: hiding removes it, which frees its
//! drawable and atlas, and the next show creates it again. In the
//! experiment's benchmark that kept the process at about 44 MB idle,
//! where ordering the window out grew it to about 79 MB.
//!
//! Everything here runs at the `App` level. Views call in through
//! `cx.defer`, because these functions update the launcher's window and an
//! entity cannot be updated inside its own update.
//!
//! What outlives the window (the kept query, the prepared mascot, the
//! recent characters) is the process-wide `LauncherSession` model; this
//! module applies its rules when the window shows, hides and dismisses.
//!
//! TODO: a window-scoped `LauncherModel` (F6).

use std::sync::Arc;

use gpui::{App, Entity, Global, WindowHandle};
use torchsnap_core::control::host::StatusReport;
use torchsnap_core::control::snapshot::LauncherSnapshot;
use torchsnap_platform::MainThreadPlatform;
use torchsnap_ui::assets::HeroIconAssets;

use super::Launcher;
use super::mascot_lifecycle;
use crate::models::launcher_session::{LauncherSession, PreparedMascot};
use crate::models::settings::SettingsModel;
use crate::ports::launcher::LauncherPort;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};

/// The launcher window's handles: its port, its window while one exists,
/// and the process-wide session it reads and writes.
pub struct LauncherWindow {
    pub port: Arc<dyn LauncherPort>,
    pub hero_icons: Arc<HeroIconAssets>,
    pub session: Entity<LauncherSession>,
    pub settings: Entity<SettingsModel>,
}

impl Global for LauncherWindow {}

impl LauncherWindow {
    pub fn new(
        port: Arc<dyn LauncherPort>,
        hero_icons: Arc<HeroIconAssets>,
        session: Entity<LauncherSession>,
        settings: Entity<SettingsModel>,
    ) -> Self {
        Self {
            port,
            hero_icons,
            session,
            settings,
        }
    }
}

pub fn session(cx: &App) -> &LauncherWindow {
    cx.global::<LauncherWindow>()
}

/// The mascot the launcher shows, if one is prepared.
pub fn prepared_mascot(cx: &App) -> Option<PreparedMascot> {
    session(cx).session.read(cx).mascot().cloned()
}

/// The launcher is visible exactly while its window exists.
pub fn is_visible(cx: &App) -> bool {
    registry::is_open(WindowId::Launcher, cx)
}

/// The view of the launcher window while one exists.
pub fn launcher_window(cx: &App) -> Option<WindowHandle<Launcher>> {
    registry::window_handle::<Launcher>(cx)
}

pub fn toggle(cx: &mut App) {
    if is_visible(cx) {
        dismiss(cx);
    } else {
        show(cx);
    }
}

/// Opens the launcher on the work area of the screen under the cursor and
/// makes it key without activating the app.
pub fn show(cx: &mut App) {
    if is_visible(cx) {
        return;
    }
    crate::platform::sync_reduce_motion(cx);
    if let Some(platform) = MainThreadPlatform::current()
        && let Some(screen) = crate::shell::present::panel_screen(&platform)
    {
        mascot_lifecycle::fit_to_screen(screen.scale, cx);
    }
    // `open` logs a failure itself.
    registry::open(OpenRequest::Launcher, cx).ok();
}

/// The query the session kept for the window that opens next.
pub fn take_pending_query(cx: &mut App) -> Option<String> {
    let session_model = cx.try_global::<LauncherWindow>()?.session.clone();
    session_model.update(cx, |session, _| session.take_query())
}

/// Closes the window, after emptying the query, the selection and the
/// error with `reset`. Without `reset` the window's query goes to the
/// session for the next show. Returns whether the launcher was visible.
fn hide_window(reset: bool, cx: &mut App) -> bool {
    let Some(handle) = launcher_window(cx) else {
        return false;
    };
    let query = handle
        .update(cx, |launcher, window, cx| {
            let query = launcher.snapshot(false, window, cx).query;
            if reset {
                launcher.reset(window, cx);
            }
            query
        })
        .ok();
    registry::force_close(WindowId::Launcher, cx);
    if !reset && let Some(query) = query {
        let session_model = session(cx).session.clone();
        session_model.update(cx, |session, cx| session.keep_query(query, cx));
    }
    true
}

/// Hides the launcher and resets it for the next show: empty query, first
/// row, no error. A query kept for the next show is dropped too, as the
/// control channel's `dismiss` expects. Draws the next mascot after a hide.
pub fn dismiss(cx: &mut App) {
    let session_model = session(cx).session.clone();
    session_model.update(cx, |session, cx| session.clear_query(cx));
    if hide_window(true, cx) {
        mascot_lifecycle::prepare_next_mascot(cx);
    }
}

/// Hides without resetting (control channel `hide`); the next show starts
/// with the query the launcher had.
pub fn hide(cx: &mut App) {
    hide_window(false, cx);
}

// =========================================================
// Control channel
// =========================================================

pub fn status(cx: &mut App) -> StatusReport {
    let focused = launcher_window(cx)
        .and_then(|handle| {
            handle
                .update(cx, |_, window, _| window.is_window_active())
                .ok()
        })
        .unwrap_or(false);
    StatusReport {
        visible: is_visible(cx),
        focused: is_visible(cx) && focused,
        ready: true,
        target_monitor: None,
    }
}

/// Types `text` into the launcher. Without a window it waits for the next
/// show, as it would in the Tauri build's hidden page.
pub fn set_query(text: String, cx: &mut App) {
    match launcher_window(cx) {
        Some(handle) => {
            handle
                .update(cx, |launcher, window, cx| {
                    launcher.set_query(&text, window, cx)
                })
                .ok();
        }
        None => {
            let session_model = session(cx).session.clone();
            session_model.update(cx, |session, cx| session.keep_query(text, cx));
        }
    }
}

pub fn snapshot(cx: &mut App) -> LauncherSnapshot {
    let visible = is_visible(cx);
    let snapshot = launcher_window(cx).and_then(|handle| {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.snapshot(visible, window, cx)
            })
            .ok()
    });
    let pending = session(cx)
        .session
        .read(cx)
        .kept_query()
        .unwrap_or_default()
        .to_owned();
    snapshot.unwrap_or_else(|| LauncherSnapshot {
        query: pending,
        searching: false,
        results: Vec::new(),
        selected_index: None,
        inline_view: None,
        inline_view_selected: false,
        gadget_view: None,
        content_visible: false,
        input_focused: false,
    })
}
