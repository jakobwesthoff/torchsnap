// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{AppContext as _, TestAppContext};
use torchsnap_core::wasm::manifest::{EntryRef, GadgetId};

use super::super::mascot_lifecycle::{self, PreparedMascot};
use super::*;
use crate::ports::launcher::{
    ActionSlot, EntryIcon, IconBytes, PostAction, SearchHandle, SearchSink,
};
use crate::test_support::mascot_set::dir_store;
use crate::test_support::settings::{FakeSettings, settings_model};
use torchsnap_platform::MainThreadPlatform;

/// The mascot the open launcher shows.
fn prepared_mascot(cx: &App) -> Option<PreparedMascot> {
    let handle = launcher_window(cx)?;
    handle.read(cx).ok()?.mascot.clone()
}

/// A port that finds nothing.
struct EmptyPort;

impl LauncherPort for EmptyPort {
    fn search(&self, _query: String, _sink: SearchSink) -> SearchHandle {
        SearchHandle::new(|| {})
    }
    fn execute(
        &self,
        _: &EntryRef,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, torchsnap_core::error::SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: ActionSlot,
        _: torchsnap_core::gadgets::UserStamp,
    ) -> Result<PostAction, torchsnap_core::error::SharedError> {
        Ok(PostAction::KeepOpen)
    }
    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A test port opens no view.
    fn open_view(
        &self,
        _: crate::ports::launcher::OpenViewRequest,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }

    fn send(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: crate::ports::launcher::ViewInput,
        _: Option<torchsnap_core::gadgets::UserStamp>,
    ) -> Option<u64> {
        None
    }

    fn activate(
        &self,
        _: &crate::ports::launcher::ViewSession,
        _: u64,
        _: &str,
        _: ActionSlot,
        _: crate::views::activation::UserActivation,
    ) -> bool {
        false
    }

    fn report_painted(&self, _: &crate::ports::launcher::ViewSession, _: u64) {}

    fn close(&self, _: &crate::ports::launcher::ViewSession) {}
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
        .advance_clock(crate::windows::launcher::window::FADE_OUT_DURATION * 2);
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
    });
    let image = weak_mascot_image(cx);
    cx.update(hide);
    assert!(
        image.upgrade().is_some(),
        "the image stays while the window fades out"
    );
    finish_fade(cx);
    cx.update(|cx| {
        assert!(
            image.upgrade().is_none(),
            "hide frees the image when the window is gone"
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

/// The decoded image of the open launcher, held weakly so that a test
/// can tell whether anything keeps it once the window is gone.
fn weak_mascot_image(cx: &mut TestAppContext) -> std::sync::Weak<gpui::RenderImage> {
    cx.update(|cx| {
        let prepared = prepared_mascot(cx).expect("the open launcher shows a mascot");
        Arc::downgrade(&prepared.image)
    })
}

fn recent_characters(cx: &mut TestAppContext) -> usize {
    cx.update(|cx| session(cx).session.read(cx).recent_characters().len())
}

#[gpui::test]
fn the_tray_menu_opens_the_launcher_with_its_mascot(cx: &mut TestAppContext) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        crate::tray::handle(
            torchsnap_platform::TrayEvent::MenuItem {
                id: "open-launcher".to_owned(),
            },
            cx,
        );
        assert!(
            prepared_mascot(cx).is_some(),
            "the launcher opened from the menu has no mascot"
        );
    });
}

#[gpui::test]
fn opening_the_launcher_by_request_gives_it_a_mascot(cx: &mut TestAppContext) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        registry::open(OpenRequest::Launcher, cx).expect("the launcher opens");
        assert!(
            prepared_mascot(cx).is_some(),
            "a launcher opened by `window.open` has no mascot"
        );
    });
}

#[gpui::test]
fn closing_the_window_without_the_fade_frees_the_image_and_remembers_the_character(
    cx: &mut TestAppContext,
) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    cx.run_until_parked();
    let image = weak_mascot_image(cx);

    cx.update(|cx| assert!(registry::close(WindowId::Launcher, cx)));
    cx.run_until_parked();

    assert!(image.upgrade().is_none(), "the image outlived its window");
    assert_eq!(recent_characters(cx), 1);
}

#[gpui::test]
fn a_panel_the_platform_refuses_to_show_frees_the_image(cx: &mut TestAppContext) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    fake.fail("NativeWindow::show_without_activation");
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    let image = weak_mascot_image(cx);

    cx.run_until_parked();

    cx.update(|cx| assert!(!is_visible(cx)));
    assert!(image.upgrade().is_none(), "the image outlived its window");
    assert_eq!(recent_characters(cx), 1);
}

/// Changes a mascot setting the way the settings window does.
fn set_mascot_setting(key: &str, value: serde_json::Value, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = session(cx).settings.clone();
        settings.update(cx, |settings, cx| settings.set_raw(key, value, cx));
    });
    cx.run_until_parked();
}

fn set_mascot_mode(mode: &str, cx: &mut TestAppContext) {
    set_mascot_setting("mascotMode", serde_json::json!(mode), cx);
}

fn shown_file_size(cx: &mut TestAppContext) -> u32 {
    cx.update(|cx| prepared_mascot(cx).expect("a mascot is shown").file_size)
}

#[gpui::test]
fn a_launcher_that_opens_again_takes_the_file_for_the_screen_it_opens_on(cx: &mut TestAppContext) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    fake.state().screens[0].scale = 1.0;
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    cx.run_until_parked();
    assert_eq!(shown_file_size(cx), 192, "192 points at a scale of 1");

    // Shown again inside its fade-out, now on a screen of scale 2.
    cx.update(hide);
    fake.state().screens[0].scale = 2.0;
    cx.update(show);
    cx.run_until_parked();
    assert_eq!(
        shown_file_size(cx),
        384,
        "the revived window keeps the 1x file"
    );

    // And as a new window after the fade-out, back on the 1x screen.
    cx.update(hide);
    finish_fade(cx);
    fake.state().screens[0].scale = 1.0;
    cx.update(show);
    cx.run_until_parked();
    assert_eq!(shown_file_size(cx), 192);
}

#[gpui::test]
fn a_setting_changed_while_open_decodes_for_the_scale_of_the_window(cx: &mut TestAppContext) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    // The cursor is on a 1x screen while the open launcher is on a 2x
    // one (the test window's scale).
    fake.state().screens[0].scale = 1.0;
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    cx.run_until_parked();
    assert_eq!(shown_file_size(cx), 192);

    set_mascot_setting("showNsfwMascots", serde_json::json!(true), cx);

    assert_eq!(
        shown_file_size(cx),
        384,
        "decoded for the screen under the cursor, not the window's"
    );
}

#[gpui::test]
fn a_mascot_setting_changed_while_the_launcher_is_open_reaches_its_window(cx: &mut TestAppContext) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    cx.run_until_parked();
    let before = cx.update(|cx| prepared_mascot(cx).expect("a mascot is shown"));
    let old_image = Arc::downgrade(&before.image);
    let variant = before.variant.clone();
    drop(before);

    set_mascot_mode("sidekick", cx);

    let after = cx.update(|cx| prepared_mascot(cx).expect("a mascot is shown"));
    assert_eq!(after.variant, variant, "only the mode changed");
    assert_eq!(
        after.mode,
        crate::shared::launcher_parts::mascot::MascotMode::Sidekick
    );
    assert!(old_image.upgrade().is_none(), "the replaced image is held");
}

#[gpui::test]
fn a_mascot_setting_changed_during_the_fade_out_applies_when_the_launcher_comes_back(
    cx: &mut TestAppContext,
) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    cx.run_until_parked();
    cx.update(hide);

    set_mascot_mode("sidekick", cx);
    cx.update(show);
    cx.run_until_parked();

    let mascot = cx.update(|cx| prepared_mascot(cx).expect("a mascot is shown"));
    assert_eq!(
        mascot.mode,
        crate::shared::launcher_parts::mascot::MascotMode::Sidekick
    );
}

#[gpui::test]
fn the_launcher_opened_from_the_tray_follows_the_systems_reduce_motion(cx: &mut TestAppContext) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    fake.state().reduce_motion = true;
    cx.update(|cx| {
        cx.set_global(crate::app_state::AppState::new(fake.platform()));
        install_with_mascots(cx);
        crate::tray::handle(
            torchsnap_platform::TrayEvent::MenuItem {
                id: "open-launcher".to_owned(),
            },
            cx,
        );
    });
    cx.run_until_parked();

    cx.update(dismiss);

    cx.update(|cx| {
        assert!(
            !registry::is_closing(WindowId::Launcher, cx),
            "the window fades out although the system asks for no motion"
        );
        assert!(launcher_window(cx).is_none());
    });
}

#[gpui::test]
fn a_launcher_closed_without_a_fade_is_remembered_before_the_next_draw(cx: &mut TestAppContext) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        torchsnap_ui::theme::Theme::set_reduce_motion(true, cx);
    });
    let character = |cx: &App| {
        prepared_mascot(cx)
            .and_then(|mascot| mascot.info)
            .map(|info| info.character)
            .expect("a mascot is shown")
    };

    let (first, second) = cx.update(|cx| {
        show(cx);
        let first = character(cx);
        dismiss(cx);
        show(cx);
        (first, character(cx))
    });

    assert_ne!(first, second, "the same character twice in a row");
}

#[gpui::test]
fn nothing_but_the_window_holds_the_launcher_view(cx: &mut TestAppContext) {
    torchsnap_platform::fake::Fake::new()
        .main_thread()
        .install();
    cx.update(|cx| {
        install_with_mascots(cx);
        show(cx);
    });
    let view = cx.update(|cx| {
        launcher_window(cx)
            .expect("the window is open")
            .root(cx)
            .expect("the root view")
            .downgrade()
    });

    cx.update(|cx| registry::force_close(WindowId::Launcher, cx));
    cx.run_until_parked();

    assert!(view.upgrade().is_none(), "the view outlived its window");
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
