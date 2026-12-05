// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's life outside its view: the one window, showing and
//! hiding it, the query kept while it is hidden, and the mascot prepared
//! for the next show.
//!
//! The window exists only while shown: the registry removes it on hide,
//! which frees its drawable and atlas, and the next show creates it again. In the
//! experiment's benchmark that kept the process at about 44 MB idle,
//! where ordering the window out grew it to about 79 MB.
//!
//! Everything here runs at the `App` level. Views call in through
//! `cx.defer`, because these functions update the launcher's window and an
//! entity cannot be updated inside its own update.
//!
//! TODO: split into the window's `LauncherModel` and a process-wide
//! `LauncherSession` model (F6).

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Global, RenderImage, WindowHandle};
use torchsnap_core::control::host::StatusReport;
use torchsnap_core::control::snapshot::LauncherSnapshot;
use torchsnap_platform::MainThreadPlatform;
use torchsnap_ui::assets::HeroIconAssets;

use super::Launcher;
use crate::ports::launcher::LauncherPort;
use crate::shared::launcher_parts::mascot::{
    self, MascotCatalog, MascotInfo, MascotMode, RecentCharacters,
};
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};

/// The mascot drawn for the next show, already decoded.
#[derive(Clone)]
pub struct PreparedMascot {
    pub mode: MascotMode,
    pub info: Option<MascotInfo>,
    pub image: Arc<RenderImage>,
}

/// What outlives the launcher window.
pub struct LauncherSession {
    pub port: Arc<dyn LauncherPort>,
    pub hero_icons: Arc<HeroIconAssets>,
    repo_root: PathBuf,
    mascots: Option<Arc<MascotCatalog>>,
    recent_mascots: RecentCharacters,
    pub mascot: Option<PreparedMascot>,
    /// A control-channel query that arrived while no window existed. The
    /// next window opens with it.
    pub(super) pending_query: Option<String>,
}

impl Global for LauncherSession {}

impl LauncherSession {
    pub fn new(
        port: Arc<dyn LauncherPort>,
        hero_icons: Arc<HeroIconAssets>,
        repo_root: PathBuf,
    ) -> Self {
        let mascots = match MascotCatalog::load(&repo_root) {
            Ok(catalog) => Some(Arc::new(catalog)),
            Err(error) => {
                log::warn!("no mascots: {error}");
                None
            }
        };
        Self {
            port,
            hero_icons,
            repo_root,
            mascots,
            recent_mascots: RecentCharacters::default(),
            mascot: None,
            pending_query: None,
        }
    }
}

/// The query that arrived while no window existed, for the window that
/// opens next.
pub fn take_pending_query(cx: &mut App) -> Option<String> {
    if !cx.has_global::<LauncherSession>() {
        return None;
    }
    cx.global_mut::<LauncherSession>().pending_query.take()
}

pub fn session(cx: &App) -> &LauncherSession {
    cx.global::<LauncherSession>()
}

/// The launcher is visible exactly while its window exists.
pub fn is_visible(cx: &App) -> bool {
    registry::is_open(WindowId::Launcher, cx)
}

/// The view of the launcher window while one exists.
pub fn launcher_window(cx: &App) -> Option<WindowHandle<Launcher>> {
    registry::window_handle::<Launcher>(cx)
}

// =========================================================
// Window
// =========================================================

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
    // `open` logs a failure itself.
    registry::open(OpenRequest::Launcher, cx).ok();
}

/// Closes the window, after emptying the query, the selection and the
/// error with `reset`. Returns whether the launcher was visible.
fn hide_window(reset: bool, cx: &mut App) -> bool {
    let Some(handle) = launcher_window(cx) else {
        return false;
    };
    if reset {
        handle
            .update(cx, |launcher, window, cx| launcher.reset(window, cx))
            .ok();
    }
    registry::force_close(WindowId::Launcher, cx);
    true
}

/// Hides the launcher and resets it for the next show: empty query, first
/// row, no error. A query that waits for the next show is dropped too, as
/// the control channel's `dismiss` expects. Draws the next mascot after a
/// hide.
pub fn dismiss(cx: &mut App) {
    cx.global_mut::<LauncherSession>().pending_query = None;
    if hide_window(true, cx) {
        prepare_next_mascot(cx);
    }
}

/// Hides without resetting (control channel `hide`).
///
/// TODO: keep the query for the next show, which the removed window loses
/// today (F6, `LauncherSession`).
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
        None => cx.global_mut::<LauncherSession>().pending_query = Some(text),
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
    let pending = session(cx).pending_query.clone().unwrap_or_default();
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

// =========================================================
// Mascot
// =========================================================

/// Draws the mascot for the next show and decodes it in the background.
/// The previous image leaves the atlas once the new one is ready, so only
/// one mascot's pixels are held at a time.
pub fn prepare_next_mascot(cx: &mut App) {
    let session = session(cx);
    let setting = |key: &str| session.port.setting(key);
    let mode = MascotMode::from_setting(setting("mascotMode").as_ref().and_then(|v| v.as_str()));
    let random_mascots = setting("randomMascots")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let allow_nsfw = setting("showNsfwMascots")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let Some(catalog) = session.mascots.clone() else {
        return;
    };
    if mode == MascotMode::Off {
        replace_mascot(None, cx);
        return;
    }
    let variant = if random_mascots {
        mascot::draw(&catalog, allow_nsfw, &session.recent_mascots, rand::random)
    } else {
        mascot::ORIGINAL.to_owned()
    };
    let info = catalog.mascots.get(&variant).cloned();
    // A process without main-thread services (a test) draws for Retina.
    let scale =
        MainThreadPlatform::current().map_or(2.0, |platform| platform.window.main_screen_scale());
    let path = mascot::image_path(
        &session.repo_root,
        &variant,
        mascot::file_size_for(mode.size(), scale as f32),
    );

    let state = cx.global_mut::<LauncherSession>();
    if let Some(info) = &info {
        state.recent_mascots.push(&info.character);
    }

    cx.spawn(async move |cx| {
        let decoded = cx
            .background_spawn(async move { mascot::decode(&path, mode == MascotMode::Sidekick) })
            .await;
        match decoded {
            Ok(image) => {
                cx.update(|cx| replace_mascot(Some(PreparedMascot { mode, info, image }), cx))
            }
            Err(error) => log::warn!("mascot {variant}: {error}"),
        }
    })
    .detach();
}

fn replace_mascot(next: Option<PreparedMascot>, cx: &mut App) {
    let previous = std::mem::replace(&mut cx.global_mut::<LauncherSession>().mascot, next);
    if let Some(previous) = previous {
        cx.drop_image(previous.image, None);
    }
    cx.refresh_windows();
}
