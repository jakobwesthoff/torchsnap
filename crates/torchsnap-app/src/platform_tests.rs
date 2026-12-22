// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::bridge::main_thread::Recorder;
use gpui::TestAppContext;
use torchsnap_platform::HotkeyBinding;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::theme::Theme;

use super::*;
use crate::test_support::settings::{FakeSettings, settings_model};

#[gpui::test]
fn the_system_setting_reaches_the_theme_and_follows_changes(cx: &mut TestAppContext) {
    let fake = Fake::new();
    cx.update(|cx| {
        apply_reduce_motion(&fake, cx);
        assert!(!Theme::of(cx).reduce_motion);
        fake.state().reduce_motion = true;
        apply_reduce_motion(&fake, cx);
        assert!(Theme::of(cx).reduce_motion);
        fake.state().reduce_motion = false;
        apply_reduce_motion(&fake, cx);
        assert!(!Theme::of(cx).reduce_motion);
    });
}

/// The fake as the platform's appearance service, and the queue the
/// watcher posts to, which the test drains itself.
fn watched(fake: &Fake) -> Recorder {
    let appearance: Arc<dyn SystemAppearance> = Arc::new(fake.clone());
    let (main_thread, recorder) = MainThread::recording();
    watch_reduce_motion(&appearance, Some(main_thread));
    recorder
}

#[gpui::test]
fn a_system_change_reaches_the_theme_through_the_main_thread_queue(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let mut queue = watched(&fake);
    cx.update(|cx| {
        queue.run_pending(cx);
        assert!(!Theme::of(cx).reduce_motion);
    });

    fake.set_reduce_motion(true);
    cx.update(|cx| {
        assert!(
            !Theme::of(cx).reduce_motion,
            "the theme changes on the foreground, not in the system's callback"
        );
        queue.run_pending(cx);
        assert!(Theme::of(cx).reduce_motion);
    });

    fake.set_reduce_motion(false);
    cx.update(|cx| {
        queue.run_pending(cx);
        assert!(!Theme::of(cx).reduce_motion);
    });
}

#[gpui::test]
fn a_change_made_before_watching_is_picked_up_at_once(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state().reduce_motion = true;
    let mut queue = watched(&fake);
    cx.update(|cx| {
        assert!(queue.run_pending(cx) > 0, "the first read is queued");
        assert!(Theme::of(cx).reduce_motion);
    });
}

fn binding() -> HotkeyBinding {
    HotkeyBinding {
        key: "global_shortcut".to_owned(),
        accelerator: "shift+alt+KeyL".parse().expect("a valid accelerator"),
    }
}

#[gpui::test]
fn the_app_is_regular_for_a_moment_and_then_accessory_again(cx: &mut TestAppContext) {
    let fake = Fake::new();
    cx.update(|cx| announce_to_window_managers(fake.main_thread().activation, cx));
    assert_eq!(fake.calls(), ["AppActivation::set_regular_activation true"]);

    cx.executor()
        .advance_clock(REGULAR_DURATION - Duration::from_millis(1));
    assert_eq!(fake.calls().len(), 1, "still Regular before the phase ends");

    cx.executor().advance_clock(Duration::from_millis(1));
    assert_eq!(
        fake.calls(),
        [
            "AppActivation::set_regular_activation true",
            "AppActivation::set_regular_activation false"
        ]
    );
}

#[gpui::test]
fn the_startup_phase_ends_in_the_switch_on_when_the_dock_is_shown(cx: &mut TestAppContext) {
    let fake = Fake::new();
    cx.update(|cx| {
        let settings = settings_model(
            FakeSettings::new([("show_in_dock", serde_json::json!(true))]),
            cx,
        );
        announce_to_window_managers(fake.main_thread().activation, cx);
        crate::dock::start(fake.main_thread().activation, settings, cx);
    });

    cx.executor().advance_clock(REGULAR_DURATION);

    assert_eq!(
        fake.calls(),
        [
            "AppActivation::set_regular_activation true",
            "AppActivation::set_regular_activation true",
            "AppActivation::set_regular_activation true"
        ],
        "the announcement, the Dock setting and the end of the phase; never Accessory"
    );
}

#[gpui::test]
fn switching_the_dock_on_during_the_startup_phase_keeps_the_app_regular(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let settings = cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        announce_to_window_managers(fake.main_thread().activation, cx);
        crate::dock::start(fake.main_thread().activation, settings.clone(), cx);
        settings
    });
    cx.executor().advance_clock(REGULAR_DURATION / 2);
    cx.update(|cx| {
        settings.update(cx, |settings, cx| {
            settings.set::<torchsnap_base::settings::keys::ShowInDock>(true, cx);
        });
    });
    cx.run_until_parked();

    cx.executor().advance_clock(REGULAR_DURATION);

    assert_eq!(
        fake.calls(),
        [
            "AppActivation::set_regular_activation true",
            "AppActivation::set_regular_activation true",
            "AppActivation::set_regular_activation true"
        ],
        "the announcement, the switch and the end of the phase; never Accessory"
    );
}

#[test]
fn a_test_instance_registers_no_global_shortcut() {
    let fake = Fake::new();
    let mut main_thread = fake.main_thread();

    isolate_from_the_desktop(&mut main_thread);
    let refused = main_thread.hotkeys.replace(vec![binding()]);

    assert_eq!(refused.keys().collect::<Vec<_>>(), ["global_shortcut"]);
    assert!(fake.state().hotkeys.is_empty());
}

#[test]
fn alerts_stay_off_for_a_test_instance_and_for_a_refused_one() {
    assert!(alerts_isolated(&Ok(true)));
    assert!(alerts_isolated(&Err(anyhow::anyhow!(
        "the flag is set without a profile"
    ))));
    assert!(!alerts_isolated(&Ok(false)));
}

#[test]
fn a_normal_instance_registers_its_shortcut() {
    let fake = Fake::new();

    let refused = fake.main_thread().hotkeys.replace(vec![binding()]);

    assert!(refused.is_empty());
    assert_eq!(fake.state().hotkeys.len(), 1);
}

#[gpui::test]
fn the_start_installs_what_the_windows_and_models_read(cx: &mut TestAppContext) {
    // A recorder stands where a test puts one; the install replaces it with
    // the surface of the running app.
    let recorder = cx.update(crate::test_support::surface::Recorder::install);

    cx.update(|cx| install_app_services(Fake::new().platform(), Arc::default(), cx));

    cx.update(|cx| {
        assert!(cx.has_global::<AppState>());
        assert!(cx.has_global::<Hotkeys>());
        assert!(matches!(
            crate::models::app_pool::AppPool::of(cx),
            crate::bridge::call::BlockingPool::Core
        ));
        crate::shell::surface::Surface::of(cx).activate(cx);
    });
    assert_eq!(recorder.activations(), 0, "the recorder was replaced");
}

/// The app on Linux takes the services of `torchsnap_platform::linux`, so a
/// debug build finds the mascot set in its checkout.
#[cfg(all(target_os = "linux", debug_assertions))]
#[gpui::test]
fn the_linux_build_takes_the_linux_platform_services(cx: &mut TestAppContext) {
    let (platform, _) = cx.update(|cx| native::build(&PlatformSinks::discard(), cx));

    assert!(
        platform
            .resources
            .resolve(torchsnap_platform::ResourceName::Mascots)
            .is_some()
    );
}

/// The test app runs without a display server, so the services GPUI's
/// display connection carries are put in by the server's name.
#[cfg(target_os = "linux")]
#[gpui::test]
fn gadgets_copy_through_gpui_where_there_is_a_display_server(cx: &mut TestAppContext) {
    use torchsnap_platform::linux::DisplayServer;

    let (main_thread, mut recorder) = MainThread::recording();
    for server in [DisplayServer::Wayland, DisplayServer::X11] {
        let clipboard = native::clipboard(server, Some(main_thread.clone()))
            .expect("a display server has a clipboard");

        clipboard.write_text("copied").expect("queued");

        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    }

    assert!(native::clipboard(DisplayServer::None, Some(main_thread)).is_none());
    assert!(native::clipboard(DisplayServer::Wayland, None).is_none());
}

/// A checkout laid out like the repository, with the emoji font in it or not.
#[cfg(target_os = "linux")]
fn resources_of_a_checkout(
    with_font: bool,
) -> (tempfile::TempDir, impl torchsnap_platform::Resources) {
    let repo = tempfile::tempdir().expect("tempdir");
    if with_font {
        let font = repo
            .path()
            .join(torchsnap_platform::ResourceName::EmojiFont.checkout_path());
        std::fs::create_dir_all(font.parent().expect("below fonts/")).expect("create fonts dir");
        std::fs::write(font, b"font").expect("create font");
    }
    let resources = torchsnap_platform::ResourceLookup::with_places(
        torchsnap_platform::InstallLayout::UNIX_PREFIX,
        None,
        None,
        Some(repo.path().to_owned()),
    );
    (repo, resources)
}

#[cfg(target_os = "linux")]
#[test]
fn the_emoji_font_of_the_install_goes_to_the_text_system() {
    let (repo, resources) = resources_of_a_checkout(true);
    let mut registered = None;

    register_emoji_font(&resources, |path| {
        registered = Some(path.to_owned());
        Ok(())
    });

    assert_eq!(
        registered,
        Some(repo.path().join("assets/fonts/TorchsnapEmoji.ttf"))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn an_install_without_the_emoji_font_registers_nothing() {
    let (_repo, resources) = resources_of_a_checkout(false);

    register_emoji_font(&resources, |_| panic!("there is no font to register"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_refused_emoji_font_does_not_stop_the_start() {
    let (_repo, resources) = resources_of_a_checkout(true);

    register_emoji_font(&resources, |_| Err(anyhow::anyhow!("not a font")));
}

/// GPUI names the display server it connected to, and the session takes
/// that name as its display server. A name GPUI does not use is none.
#[cfg(target_os = "linux")]
#[test]
fn gpuis_compositor_name_gives_the_display_server() {
    use torchsnap_platform::linux::DisplayServer;

    assert_eq!(native::display_server("Wayland"), DisplayServer::Wayland);
    assert_eq!(native::display_server("X11"), DisplayServer::X11);
    assert_eq!(native::display_server("headless"), DisplayServer::None);
    assert_eq!(native::display_server(""), DisplayServer::None);
}
