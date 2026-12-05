// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's life outside its view: the one window, showing and
//! hiding it, the query kept while it is hidden, and the mascot prepared
//! for the next show.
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
//! TODO: make the launcher a `WindowSpec` with a window-scoped
//! `LauncherModel` (F7).

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Bounds, Entity, Global, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, px, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use torchsnap_core::control::host::StatusReport;
use torchsnap_core::control::snapshot::LauncherSnapshot;
use torchsnap_platform::MainThreadPlatform;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::theme;

use super::placement;
use super::{CARD_TOP_OFFSET, Launcher, WINDOW_WIDTH};
use crate::models::launcher_session::{LauncherSession, PreparedMascot};
use crate::models::settings::SettingsModel;
use crate::ports::launcher::LauncherPort;
use crate::shared::launcher_parts::mascot::{self, MascotCatalog, MascotDirs, MascotMode};
use crate::shell::registry;
use torchsnap_core::settings::keys;

/// The launcher window's handles: its port, its window while one exists,
/// and the process-wide session it reads and writes.
pub struct LauncherWindow {
    pub port: Arc<dyn LauncherPort>,
    pub hero_icons: Arc<HeroIconAssets>,
    pub session: Entity<LauncherSession>,
    pub settings: Entity<SettingsModel>,
    window: Option<WindowHandle<Launcher>>,
    visible: bool,
    mascot_images: Option<PathBuf>,
    mascots: Option<Arc<MascotCatalog>>,
}

impl Global for LauncherWindow {}

impl LauncherWindow {
    pub fn new(
        port: Arc<dyn LauncherPort>,
        hero_icons: Arc<HeroIconAssets>,
        mascot_dirs: Option<MascotDirs>,
        session: Entity<LauncherSession>,
        settings: Entity<SettingsModel>,
    ) -> Self {
        let mascots = mascot_dirs.as_ref().and_then(|dirs| {
            MascotCatalog::load(&dirs.derived)
                .map(Arc::new)
                .map_err(|error| log::warn!("no mascots: {error}"))
                .ok()
        });
        if mascot_dirs.is_none() {
            log::warn!("no mascots: the export is not in the resources");
        }
        Self {
            port,
            hero_icons,
            session,
            settings,
            window: None,
            visible: false,
            mascot_images: mascot_dirs.map(|dirs| dirs.images),
            mascots,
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

pub fn is_visible(cx: &App) -> bool {
    cx.try_global::<LauncherWindow>()
        .is_some_and(|session| session.visible)
}

/// The view of the launcher window while one exists.
pub fn launcher_window(cx: &App) -> Option<WindowHandle<Launcher>> {
    cx.try_global::<LauncherWindow>()
        .and_then(|session| session.window)
}

fn raw_handle(window: &Window) -> Option<RawWindowHandle> {
    HasWindowHandle::window_handle(window)
        .ok()
        .map(|handle| handle.as_raw())
}

// =========================================================
// Window
// =========================================================

/// Creates the launcher window, hidden. Its size and place are set on show.
fn open_window(cx: &mut App) -> Option<WindowHandle<Launcher>> {
    let bounds = Bounds::new(
        point(px(0.), px(0.)),
        size(px(WINDOW_WIDTH), px(CARD_TOP_OFFSET + 60.)),
    );
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // No titlebar: GPUI hides the title and makes the bar
            // transparent; `prepare_panel` hides the buttons.
            titlebar: None,
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            focus: false,
            show: false,
            ..Default::default()
        },
        |window, cx| {
            if let (Some(platform), Some(handle)) =
                (MainThreadPlatform::current(), raw_handle(window))
                && let Err(error) = platform.window.prepare_panel(handle)
            {
                log::warn!("{error}");
            }
            theme::set_appearance(window.appearance(), cx);
            cx.new(|cx| Launcher::new(window, cx))
        },
    );
    match opened {
        Ok(handle) => {
            cx.global_mut::<LauncherWindow>().window = Some(handle);
            Some(handle)
        }
        Err(error) => {
            log::error!("the launcher window did not open: {error}");
            None
        }
    }
}

pub fn toggle(cx: &mut App) {
    if is_visible(cx) {
        dismiss(cx);
    } else {
        show(cx);
    }
}

/// Places the launcher on the work area of the screen under the cursor and
/// makes it key without activating the app.
pub fn show(cx: &mut App) {
    if is_visible(cx) {
        return;
    }
    let Some(handle) = launcher_window(cx).or_else(|| open_window(cx)) else {
        return;
    };
    let session_model = session(cx).session.clone();
    let pending_query = session_model.update(cx, |session, _| session.take_query());
    let shown = handle.update(cx, |launcher, window, cx| {
        if let Some(query) = pending_query {
            launcher.set_query(&query, window, cx);
        }
        theme::set_appearance(window.appearance(), cx);
        crate::platform::sync_reduce_motion(cx);
        launcher.prepare_show(window, cx);
        let (Some(platform), Some(raw)) = (MainThreadPlatform::current(), raw_handle(window))
        else {
            return false;
        };
        let Some(work_area) =
            placement::work_area_under_cursor(&platform.window.screens(), platform.window.cursor())
        else {
            return false;
        };
        let frame = placement::launcher_frame(
            work_area,
            f64::from(WINDOW_WIDTH),
            f64::from(launcher.window_height()),
            f64::from(CARD_TOP_OFFSET),
        );
        let placed = platform
            .window
            .set_frame(raw, frame)
            .and_then(|()| platform.window.show_without_activation(raw));
        if let Err(error) = &placed {
            log::warn!("{error}");
        }
        placed.is_ok()
    });
    if matches!(shown, Ok(true)) {
        cx.global_mut::<LauncherWindow>().visible = true;
    }
}

/// Removes the window, after emptying the query, the selection and the
/// error with `reset`. Without `reset` the window's query goes to the
/// session for the next show. Returns whether the launcher was visible.
fn hide_window(reset: bool, cx: &mut App) -> bool {
    let was_visible = is_visible(cx);
    cx.global_mut::<LauncherWindow>().visible = false;
    let Some(handle) = launcher_window(cx) else {
        return was_visible;
    };
    let query = handle
        .update(cx, |launcher, window, cx| {
            let query = launcher.snapshot(false, window, cx).query;
            if reset {
                launcher.reset(window, cx);
            }
            if was_visible {
                registry::remove_window(window);
            }
            query
        })
        .ok();
    if !reset && let Some(query) = query {
        let session_model = session(cx).session.clone();
        session_model.update(cx, |session, cx| session.keep_query(query, cx));
    }
    if was_visible {
        cx.global_mut::<LauncherWindow>().window = None;
    }
    was_visible
}

/// Hides the launcher and resets it for the next show: empty query, first
/// row, no error. A hidden launcher is reset too, as the control
/// channel's `dismiss` expects. Draws the next mascot after a hide.
pub fn dismiss(cx: &mut App) {
    let session_model = session(cx).session.clone();
    session_model.update(cx, |session, cx| session.clear_query(cx));
    if hide_window(true, cx) {
        prepare_next_mascot(cx);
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

// =========================================================
// Mascot
// =========================================================

/// Draws the mascot for the next show and decodes it in the background.
/// The previous image leaves the atlas once the new one is ready, so only
/// one mascot's pixels are held at a time.
pub fn prepare_next_mascot(cx: &mut App) {
    let session = session(cx);
    // The settings model, not the store: a switch flipped a moment ago is
    // in the model at once and in the store only after the quiet period.
    let settings = session.settings.read(cx);
    let mode = MascotMode::from_setting(Some(&settings.get::<keys::MascotMode>()));
    let random_mascots = settings.get::<keys::RandomMascots>();
    let allow_nsfw = settings.get::<keys::ShowNsfwMascots>();

    let (Some(catalog), Some(images_dir)) =
        (session.mascots.clone(), session.mascot_images.clone())
    else {
        return;
    };
    if mode == MascotMode::Off {
        replace_mascot(None, cx);
        return;
    }
    let variant = if random_mascots {
        let recent = session.session.read(cx).recent_characters();
        mascot::draw(&catalog, allow_nsfw, recent, rand::random)
    } else {
        mascot::ORIGINAL.to_owned()
    };
    let info = catalog.mascots.get(&variant).cloned();
    // A process without main-thread services (a test) draws for Retina.
    let scale =
        MainThreadPlatform::current().map_or(2.0, |platform| platform.window.main_screen_scale());
    let path = mascot::image_path(
        &images_dir,
        &variant,
        mascot::file_size_for(mode.size(), scale as f32),
    );

    if let Some(info) = &info {
        let session_model = session.session.clone();
        session_model.update(cx, |session, _| {
            session.push_recent_character(&info.character)
        });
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
    let session_model = session(cx).session.clone();
    let previous = session_model.update(cx, |session, cx| session.replace_mascot(next, cx));
    if let Some(previous) = previous {
        cx.drop_image(previous.image, None);
    }
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use serde_json::json;

    use super::*;
    use crate::ports::launcher::{
        ActionSlot, EntryIcon, IconBytes, PostAction, SearchHandle, SearchSink,
    };
    use crate::test_support::settings::{FakeSettings, settings_model};
    use torchsnap_platform::macos::resources::MacResources;

    /// A port whose own settings read says the mascot is centred, so a
    /// mascot drawn by this port's reading would appear.
    struct CentredPort;

    impl LauncherPort for CentredPort {
        fn search(&self, _query: String, _sink: SearchSink) -> SearchHandle {
            SearchHandle::new(|| {})
        }
        fn execute(&self, _: &str, _: &str, _: ActionSlot) -> Result<PostAction, String> {
            Ok(PostAction::KeepOpen)
        }
        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            None
        }
        fn setting(&self, key: &str) -> Option<serde_json::Value> {
            (key == "mascotMode").then(|| json!("center"))
        }
    }

    #[gpui::test]
    fn the_mascot_follows_the_settings_model_before_the_change_is_saved(cx: &mut TestAppContext) {
        let store = FakeSettings::new([("mascotMode", json!("center"))]);
        let session = cx.update(|cx| {
            let settings = settings_model(store.clone(), cx);
            let session = cx.new(|_| LauncherSession::default());
            cx.set_global(LauncherWindow::new(
                Arc::new(CentredPort),
                Arc::new(HeroIconAssets::new()),
                MascotDirs::from_resources(&MacResources::new()),
                session.clone(),
                settings.clone(),
            ));
            settings.update(cx, |settings, cx| {
                settings.set::<keys::MascotMode>("off".to_owned(), cx);
            });
            prepare_next_mascot(cx);
            session
        });
        cx.run_until_parked();

        assert!(store.writes().is_empty(), "the change is not saved yet");
        assert!(session.read_with(cx, |session, _| session.mascot().is_none()));
    }
}
