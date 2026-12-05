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
//! TODO: a window-scoped `LauncherModel` (F6).

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global, WindowHandle};
use torchsnap_core::control::host::StatusReport;
use torchsnap_core::control::snapshot::LauncherSnapshot;
use torchsnap_platform::MainThreadPlatform;
use torchsnap_ui::assets::HeroIconAssets;

use super::Launcher;
use crate::models::launcher_session::{LauncherSession, PreparedMascot};
use crate::models::settings::SettingsModel;
use crate::ports::launcher::LauncherPort;
use crate::shared::launcher_parts::mascot::{self, MascotCatalog, MascotDirs, MascotMode};
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};
use torchsnap_core::settings::keys;

/// The launcher window's handles: its port, its window while one exists,
/// and the process-wide session it reads and writes.
pub struct LauncherWindow {
    pub port: Arc<dyn LauncherPort>,
    pub hero_icons: Arc<HeroIconAssets>,
    pub session: Entity<LauncherSession>,
    pub settings: Entity<SettingsModel>,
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

/// What the control channel's `snapshot` answers: the open window's own
/// snapshot, the one `window.snapshot` returns, or the state the next
/// show will start from when there is no window.
pub fn snapshot(cx: &mut App) -> LauncherSnapshot {
    let snapshot = registry::snapshot(WindowId::Launcher, cx)
        .ok()
        .and_then(|value| serde_json::from_value(value).ok());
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

    #[gpui::test]
    fn the_control_snapshot_is_the_open_windows_snapshot(cx: &mut TestAppContext) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        let snapshot = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new([]), cx);
            let session = cx.new(|_| LauncherSession::default());
            cx.set_global(LauncherWindow::new(
                Arc::new(CentredPort),
                Arc::new(HeroIconAssets::new()),
                MascotDirs::from_resources(&MacResources::new()),
                session,
                settings,
            ));
            registry::register::<Launcher>(cx);
            show(cx);
            set_query("fire".to_owned(), cx);
            (
                registry::snapshot(WindowId::Launcher, cx).expect("the launcher is open"),
                snapshot(cx),
            )
        });

        let (window_snapshot, control_snapshot) = snapshot;
        assert_eq!(window_snapshot["query"], "fire");
        assert_eq!(
            window_snapshot,
            serde_json::to_value(&control_snapshot).expect("serializes")
        );
    }

    #[gpui::test]
    fn without_a_window_the_control_snapshot_is_the_kept_query(cx: &mut TestAppContext) {
        let control_snapshot = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new([]), cx);
            let session = cx.new(|_| LauncherSession::default());
            session.update(cx, |session, cx| session.keep_query("kept".to_owned(), cx));
            cx.set_global(LauncherWindow::new(
                Arc::new(CentredPort),
                Arc::new(HeroIconAssets::new()),
                MascotDirs::from_resources(&MacResources::new()),
                session,
                settings,
            ));
            snapshot(cx)
        });

        assert_eq!(control_snapshot.query, "kept");
        assert!(!control_snapshot.content_visible);
    }
}
