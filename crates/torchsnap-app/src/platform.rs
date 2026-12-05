// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Builds the platform services with the app's sinks.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global};
use torchsnap_core::app_dirs::test_instance_from_env;
use torchsnap_core::error::Chain;
use torchsnap_platform::{
    MainThreadPlatform, NativeWindow, Platform, PlatformSinks, SystemAppearance,
};
use torchsnap_ui::theme::Theme;

use crate::adapters::host_services::HotkeyHandlers;
use crate::app_state::AppState;
use crate::bridge::main_thread::MainThread;
use crate::single_instance;
use crate::tray;

/// The hotkey handlers the press sink runs, shared with the host
/// services adapter that registers them.
pub struct Hotkeys(pub Arc<HotkeyHandlers>);

impl Global for Hotkeys {}

/// Builds `Platform` into `AppState` and installs `MainThreadPlatform`
/// for the main thread.
pub fn init(cx: &mut App) {
    let handlers = Arc::new(HotkeyHandlers::default());
    let press = handlers.clone();
    let main_thread = cx.try_global::<MainThread>().cloned();
    let launch_target = main_thread.clone();
    let appearance_target = main_thread.clone();
    let sinks = PlatformSinks {
        on_hotkey: Arc::new(move |id| {
            press.press(id);
        }),
        on_launch: Arc::new(move |launch| match &launch_target {
            Some(main_thread) => {
                let action = single_instance::route(&launch);
                main_thread.post(move |cx| single_instance::deliver(action, cx));
            }
            None => log::warn!("a forwarded launch arrived before the main thread queue"),
        }),
        // The status item calls from inside an AppKit callback, so the
        // click only queues its work for the foreground.
        on_tray: Arc::new(move |event| match &main_thread {
            Some(main_thread) => main_thread.post(move |cx| tray::handle(event, cx)),
            None => log::warn!("a tray event arrived before the main thread queue"),
        }),
    };
    let (platform, mut main_thread) = build(&sinks);
    // The start steps run `main_thread` before this one, so the queue is
    // there.
    watch_reduce_motion(&platform.appearance, appearance_target);
    // A refused flag stops the start in the next step, before anything
    // registers a hotkey.
    let test_instance = test_instance_from_env();
    if alerts_isolated(&test_instance) {
        main_thread.alerts = Rc::new(torchsnap_platform::unsupported::Unsupported);
    }
    if test_instance.unwrap_or(false) {
        isolate_from_the_desktop(&mut main_thread);
    }
    announce_to_window_managers(main_thread.window.clone(), cx);
    main_thread.install();
    cx.set_global(Hotkeys(handlers));
    cx.set_global(AppState::new(platform));
}

/// How long the app stays Regular. yabai notices the switch to Regular
/// from a notification and reads the policy when it handles it, so a
/// switch back within the same run loop turn goes unseen (measured: 0 ms
/// and 1 ms fail, 10 ms to 100 ms succeed).
const REGULAR_PHASE: Duration = Duration::from_millis(100);

/// The app runs as an Accessory app from the first moment (`main.rs`), and
/// tiling window managers such as yabai only attach to apps they have seen
/// as Regular. Windows of an app they never attached to stay unmanaged, so
/// the app is Regular for [`REGULAR_PHASE`] before it drops back to
/// Accessory. With "Show in Dock" on it stays Regular: the phase ends in
/// the state `dock::shown` holds, which `dock::init` sets while the phase
/// runs.
fn announce_to_window_managers(window: Rc<dyn NativeWindow>, cx: &mut App) {
    window.set_regular_activation(true);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REGULAR_PHASE).await;
        cx.update(|cx| window.set_regular_activation(crate::dock::shown(cx)));
    })
    .detach();
}

/// A test instance runs next to the user's own Torchsnap, so it takes no
/// global shortcut from it: every registration is refused and reported as
/// a failed key.
fn isolate_from_the_desktop(main_thread: &mut MainThreadPlatform) {
    main_thread.hotkeys = Rc::new(torchsnap_platform::unsupported::Unsupported);
}

/// Whether alerts stay off: for a test instance and also for a refused
/// one (the flag without a profile), because a refused instance fails to
/// start, which is when an alert would open and wait for a click nobody
/// makes.
fn alerts_isolated(test_instance: &anyhow::Result<bool>) -> bool {
    test_instance.as_ref().map_or(true, |on| *on)
}

#[cfg(target_os = "macos")]
fn build(sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    let platform = torchsnap_platform::macos::platform(sinks);
    let main_thread = torchsnap_platform::macos::main_thread(sinks).unwrap_or_else(|error| {
        log::error!("{}", Chain(&error));
        MainThreadPlatform::unsupported()
    });
    (platform, main_thread)
}

#[cfg(not(target_os = "macos"))]
fn build(_sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    (Platform::unsupported(), MainThreadPlatform::unsupported())
}

// =========================================================
// Reduce Motion
// =========================================================

/// Copies the system's Reduce Motion setting into the theme.
pub fn apply_reduce_motion(appearance: &dyn SystemAppearance, cx: &mut App) {
    Theme::set_reduce_motion(appearance.reduce_motion(), cx);
}

/// Keeps the theme's Reduce Motion in step with the system while the app
/// runs. The platform only signals a change. The read happens in the job
/// posted to the foreground, so it runs after the system has settled on
/// the new value, and one such job runs right away to catch a change made
/// since the theme step read the setting.
pub fn watch_reduce_motion(
    appearance: &Arc<dyn SystemAppearance>,
    main_thread: Option<MainThread>,
) {
    let Some(main_thread) = main_thread else {
        log::warn!("Reduce motion cannot be followed without the main thread queue");
        return;
    };
    let read_on_the_foreground = {
        let appearance = appearance.clone();
        let main_thread = main_thread.clone();
        move || {
            let appearance = appearance.clone();
            main_thread.post(move |cx| apply_reduce_motion(&*appearance, cx));
        }
    };
    appearance.watch_reduce_motion(Arc::new(read_on_the_foreground.clone()));
    read_on_the_foreground();
}

/// Reads Reduce Motion from the system and hands it to the theme. The
/// start step of the theme runs before [`init`] builds the services, so
/// this reads the system itself instead of going through `AppState`.
/// Later changes arrive through [`watch_reduce_motion`].
pub fn read_system_reduce_motion(cx: &mut App) {
    #[cfg(target_os = "macos")]
    apply_reduce_motion(
        &torchsnap_platform::macos::appearance::MacAppearance::new(),
        cx,
    );
    #[cfg(not(target_os = "macos"))]
    apply_reduce_motion(&*Platform::unsupported().appearance, cx);
}

/// Reads Reduce Motion again from the platform services in `AppState` and
/// hands it to the theme. A window that fades reads it every time it
/// opens, so the fade follows the setting even when the platform's change
/// signal came late. Without `AppState` there is no platform to ask and
/// the theme keeps its value.
pub fn sync_reduce_motion(cx: &mut App) {
    let Some(appearance) = cx
        .try_global::<AppState>()
        .map(|state| state.platform.appearance.clone())
    else {
        return;
    };
    apply_reduce_motion(&*appearance, cx);
}

#[cfg(test)]
mod tests {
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
            key: "globalShortcut".to_owned(),
            accelerator: "shift+alt+KeyL".parse().expect("a valid accelerator"),
        }
    }

    #[gpui::test]
    fn the_app_is_regular_for_a_moment_and_then_accessory_again(cx: &mut TestAppContext) {
        let fake = Fake::new();
        cx.update(|cx| announce_to_window_managers(fake.main_thread().window, cx));
        assert_eq!(fake.calls(), ["NativeWindow::set_regular_activation true"]);

        cx.executor()
            .advance_clock(REGULAR_PHASE - Duration::from_millis(1));
        assert_eq!(fake.calls().len(), 1, "still Regular before the phase ends");

        cx.executor().advance_clock(Duration::from_millis(1));
        assert_eq!(
            fake.calls(),
            [
                "NativeWindow::set_regular_activation true",
                "NativeWindow::set_regular_activation false"
            ]
        );
    }

    #[gpui::test]
    fn the_startup_phase_ends_in_the_switch_on_when_the_dock_is_shown(cx: &mut TestAppContext) {
        let fake = Fake::new();
        cx.update(|cx| {
            let settings = settings_model(
                FakeSettings::new([("showInDock", serde_json::json!(true))]),
                cx,
            );
            announce_to_window_managers(fake.main_thread().window, cx);
            crate::dock::start(fake.main_thread().window, settings, cx);
        });

        cx.executor().advance_clock(REGULAR_PHASE);

        assert_eq!(
            fake.calls(),
            [
                "NativeWindow::set_regular_activation true",
                "NativeWindow::set_regular_activation true",
                "NativeWindow::set_regular_activation true"
            ],
            "the announcement, the Dock setting and the end of the phase; never Accessory"
        );
    }

    #[gpui::test]
    fn switching_the_dock_on_during_the_startup_phase_keeps_the_app_regular(
        cx: &mut TestAppContext,
    ) {
        let fake = Fake::new();
        let settings = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new([]), cx);
            announce_to_window_managers(fake.main_thread().window, cx);
            crate::dock::start(fake.main_thread().window, settings.clone(), cx);
            settings
        });
        cx.executor().advance_clock(REGULAR_PHASE / 2);
        cx.update(|cx| {
            settings.update(cx, |settings, cx| {
                settings.set::<torchsnap_core::settings::keys::ShowInDock>(true, cx);
            });
        });
        cx.run_until_parked();

        cx.executor().advance_clock(REGULAR_PHASE);

        assert_eq!(
            fake.calls(),
            [
                "NativeWindow::set_regular_activation true",
                "NativeWindow::set_regular_activation true",
                "NativeWindow::set_regular_activation true"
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

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["globalShortcut"]);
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
}
