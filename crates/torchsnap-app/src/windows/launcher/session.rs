// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's life outside its view: the one window, showing and
//! hiding it and the query kept while it is hidden. The mascot is drawn by
//! `mascot_lifecycle` when the window opens and released when it hides.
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
//! What outlives the window (the kept query, the shown mascot, the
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
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_jobs::LauncherJobs;
use crate::models::launcher_session::{LauncherSession, PreparedMascot};
use crate::models::settings::SettingsModel;
use crate::ports::launcher::LauncherPort;
use crate::shell::spec::{OpenRequest, WindowId};
use crate::shell::{fade, registry};

/// The launcher window's handles: its port, its window while one exists,
/// and the process-wide session it reads and writes.
pub struct LauncherWindow {
    pub port: Arc<dyn LauncherPort>,
    /// The port's calls that run gadget code or decode untrusted bytes.
    pub jobs: LauncherJobs,
    pub hero_icons: Arc<HeroIconAssets>,
    pub session: Entity<LauncherSession>,
    pub settings: Entity<SettingsModel>,
    /// Where the launcher reads which gadgets failed to start. Absent
    /// in tests that do not look at the notice.
    pub gadgets: Option<Entity<GadgetsModel>>,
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
            jobs: LauncherJobs::new(port.clone()),
            port,
            hero_icons,
            session,
            settings,
            gadgets: None,
        }
    }

    /// Runs the jobs on GPUI's test executor, which a test steps itself.
    #[cfg(any(test, feature = "test-support"))]
    pub fn on_test_executor(mut self) -> Self {
        self.jobs = self.jobs.on_test_executor();
        self
    }

    pub fn with_gadgets(mut self, gadgets: Entity<GadgetsModel>) -> Self {
        self.gadgets = Some(gadgets);
        self
    }
}

pub fn session(cx: &App) -> &LauncherWindow {
    cx.global::<LauncherWindow>()
}

/// The mascot the open launcher shows. A hidden launcher holds none.
pub fn prepared_mascot(cx: &App) -> Option<PreparedMascot> {
    session(cx).session.read(cx).mascot().cloned()
}

/// The number of the show now on screen or fading out. An action keeps the
/// number of the show it started in, for [`dismiss_if_current`].
pub fn current_show(cx: &App) -> u64 {
    session(cx).session.read(cx).current_show()
}

/// Dismisses the launcher for an action that started in show `show`, when
/// that show is still the one on screen. A late result must not hide a
/// launcher the user opened or brought back since, with or without a new
/// window: the window of a show that fades out is the same window when it
/// is shown again.
pub fn dismiss_if_current(show: u64, cx: &mut App) {
    if is_visible(cx) && current_show(cx) == show {
        dismiss(cx);
    }
}

/// The scale assumed when no screen answers, which is a Retina display.
const FALLBACK_SCALE: f64 = 2.0;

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
    // A launcher that is fading out comes back as it is, mascot included:
    // drawing another would swap the picture in a half-visible window.
    if !registry::is_closing(WindowId::Launcher, cx) {
        let scale = MainThreadPlatform::current()
            .and_then(|platform| crate::shell::present::panel_screen(&platform))
            .map_or(FALLBACK_SCALE, |screen| screen.scale);
        mascot_lifecycle::show_mascot(scale, cx);
    }
    // `open` logs a failure itself.
    torchsnap_core::best_effort::discard(
        registry::open(OpenRequest::Launcher, cx),
        "open logs its own failure",
    );
}

/// The query the session kept for the window that opens next.
pub fn take_pending_query(cx: &mut App) -> Option<String> {
    let session_model = cx.try_global::<LauncherWindow>()?.session.clone();
    session_model.update(cx, |session, _| session.take_query())
}

/// Hides the window, fading it out first. Without `reset` the window's
/// query goes to the session for the next show. Returns whether the
/// launcher was visible. A dismissed launcher is not emptied while it
/// fades: the session forgets its query, and a window that is shown again
/// before it is gone empties itself (`WindowSpec::revive`).
fn hide_window(reset: bool, cx: &mut App) -> bool {
    let Some(handle) = launcher_window(cx) else {
        return false;
    };
    // The update fails only when the window is already gone, and then
    // there is no query left to keep.
    let query = handle
        .update(cx, |launcher, window, cx| {
            launcher.snapshot(false, window, cx).query
        })
        .ok();
    // The mascot goes with the window, not at the start of the fade.
    fade::close_faded(WindowId::Launcher, mascot_lifecycle::release_mascot, cx);
    if !reset && let Some(query) = query {
        let session_model = session(cx).session.clone();
        session_model.update(cx, |session, cx| session.keep_query(query, cx));
    }
    true
}

/// Hides the launcher and resets it for the next show: empty query, first
/// row, no error. A query kept for the next show is dropped too, as the
/// control channel's `dismiss` expects.
pub fn dismiss(cx: &mut App) {
    let session_model = session(cx).session.clone();
    session_model.update(cx, |session, cx| session.clear_query(cx));
    hide_window(true, cx);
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
/// show.
pub fn set_query(text: String, cx: &mut App) {
    match launcher_window(cx) {
        Some(handle) => {
            torchsnap_ui::released::ignore_released(handle.update(cx, |launcher, window, cx| {
                launcher.set_query(&text, window, cx)
            }));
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

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, TestAppContext};

    use super::*;
    use crate::ports::launcher::{
        ActionSlot, EntryIcon, IconBytes, PostAction, SearchHandle, SearchSink,
    };
    use crate::test_support::mascot_set::dir_store;
    use crate::test_support::settings::{FakeSettings, settings_model};

    /// A port that finds nothing.
    struct EmptyPort;

    impl LauncherPort for EmptyPort {
        fn search(&self, _query: String, _sink: SearchSink) -> SearchHandle {
            SearchHandle::new(|| {})
        }
        fn execute(
            &self,
            _: &str,
            _: &str,
            _: ActionSlot,
        ) -> Result<PostAction, torchsnap_core::error::SharedError> {
            Ok(PostAction::KeepOpen)
        }
        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            None
        }
    }

    fn install(cx: &mut App) -> Entity<LauncherSession> {
        let settings = settings_model(FakeSettings::new([]), cx);
        let session = cx.new(|_| LauncherSession::default());
        cx.set_global(
            LauncherWindow::new(
                Arc::new(EmptyPort),
                Arc::new(HeroIconAssets::new()),
                session.clone(),
                settings,
            )
            .on_test_executor(),
        );
        session
    }

    #[gpui::test]
    fn the_control_snapshot_is_the_open_windows_snapshot(cx: &mut TestAppContext) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        let (window_snapshot, control_snapshot) = cx.update(|cx| {
            install(cx);
            registry::register::<Launcher>(cx);
            show(cx);
            set_query("fire".to_owned(), cx);
            (
                registry::snapshot(WindowId::Launcher, cx).expect("the launcher is open"),
                snapshot(cx),
            )
        });

        assert_eq!(window_snapshot["query"], "fire");
        assert_eq!(
            window_snapshot,
            serde_json::to_value(&control_snapshot).expect("serializes")
        );
    }

    #[gpui::test]
    fn without_a_window_the_control_snapshot_is_the_kept_query(cx: &mut TestAppContext) {
        let control_snapshot = cx.update(|cx| {
            let session = install(cx);
            session.update(cx, |session, cx| session.keep_query("kept".to_owned(), cx));
            snapshot(cx)
        });

        assert_eq!(control_snapshot.query, "kept");
        assert!(!control_snapshot.content_visible);
    }

    /// A launcher that can open, with the mascot lifecycle running over
    /// the checkout's export.
    fn install_with_mascots(cx: &mut App) {
        let session = install(cx);
        let settings = cx.global::<LauncherWindow>().settings.clone();
        mascot_lifecycle::start(
            dir_store(),
            settings,
            session,
            Box::new(|| 0.5),
            || {
                "2026-07-10T13:00:00+00:00"
                    .parse()
                    .expect("a valid timestamp")
            },
            cx,
        );
        registry::register::<Launcher>(cx);
    }

    /// Lets a window that fades out finish and be removed.
    fn finish_fade(cx: &mut TestAppContext) {
        cx.executor()
            .advance_clock(crate::windows::launcher::window::FADE_OUT * 2);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn showing_prepares_the_mascot_and_hiding_releases_it(cx: &mut TestAppContext) {
        torchsnap_platform::fake::Fake::new()
            .main_thread()
            .install();
        cx.update(|cx| {
            install_with_mascots(cx);
            assert!(
                prepared_mascot(cx).is_none(),
                "nothing is held while hidden"
            );
            show(cx);
            assert!(
                prepared_mascot(cx).is_some(),
                "the open launcher shows a mascot"
            );
            hide(cx);
            assert!(
                prepared_mascot(cx).is_some(),
                "the mascot stays while the window fades out"
            );
        });
        finish_fade(cx);
        cx.update(|cx| {
            assert!(
                prepared_mascot(cx).is_none(),
                "hide releases the image when the window is gone"
            );
            show(cx);
            assert!(
                prepared_mascot(cx).is_some(),
                "a show after hide draws anew"
            );
        });
    }

    #[gpui::test]
    fn dismissing_releases_the_mascot_and_remembers_its_character(cx: &mut TestAppContext) {
        torchsnap_platform::fake::Fake::new()
            .main_thread()
            .install();
        cx.update(|cx| {
            install_with_mascots(cx);
            show(cx);
            dismiss(cx);
        });
        finish_fade(cx);
        cx.update(|cx| {
            assert!(prepared_mascot(cx).is_none(), "dismiss releases the image");
            let recent = session(cx).session.read(cx).recent_characters().len();
            assert_eq!(recent, 1);
        });
    }

    #[gpui::test]
    fn hiding_remembers_the_shown_character_too(cx: &mut TestAppContext) {
        torchsnap_platform::fake::Fake::new()
            .main_thread()
            .install();
        cx.update(|cx| {
            install_with_mascots(cx);
            show(cx);
            hide(cx);
        });
        finish_fade(cx);
        cx.update(|cx| {
            let recent = session(cx).session.read(cx).recent_characters().len();
            assert_eq!(recent, 1);
        });
    }

    #[gpui::test]
    fn a_show_during_the_fade_out_keeps_the_mascot_on_screen(cx: &mut TestAppContext) {
        torchsnap_platform::fake::Fake::new()
            .main_thread()
            .install();
        cx.update(|cx| {
            install_with_mascots(cx);
            show(cx);
            let shown = prepared_mascot(cx).expect("a mascot is shown").image;
            hide(cx);
            show(cx);
            let kept = prepared_mascot(cx).expect("the mascot stays").image;
            assert!(
                std::sync::Arc::ptr_eq(&shown, &kept),
                "another mascot was drawn inside the window that came back"
            );
            let recent = session(cx).session.read(cx).recent_characters().len();
            assert_eq!(recent, 0, "a mascot that never left was remembered");
        });
        finish_fade(cx);
        cx.update(|cx| {
            assert!(
                prepared_mascot(cx).is_some(),
                "the cancelled close released it"
            );
        });
    }

    #[gpui::test]
    fn the_scale_of_the_screen_the_launcher_opens_on_picks_the_file(cx: &mut TestAppContext) {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.main_thread().install();
        let expected = cx.update(|cx| {
            let platform = MainThreadPlatform::current().expect("installed");
            let scale =
                crate::shell::present::panel_screen(&platform).map_or(2.0, |screen| screen.scale);
            install_with_mascots(cx);
            show(cx);
            (
                prepared_mascot(cx).expect("a mascot is shown").file_size,
                crate::shared::launcher_parts::mascot::file_size_for(192.0, scale as f32),
            )
        });
        assert_eq!(expected.0, expected.1);
    }
}
