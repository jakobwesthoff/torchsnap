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

use crate::app_state;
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
        torchsnap_core::best_effort::discard(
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
        if crate::dock::menu_actions_enabled(cx) {
            cx.hide();
        }
    });
    cx.on_action(|_: &HideOthers, cx| {
        if crate::dock::menu_actions_enabled(cx) {
            cx.hide_other_apps();
        }
    });
    cx.on_action(|_: &ShowAll, cx| {
        if crate::dock::menu_actions_enabled(cx) {
            cx.unhide_other_apps();
        }
    });
    cx.on_action(|_: &OpenSettings, cx| {
        // `open` logs a failure itself.
        torchsnap_core::best_effort::discard(
            registry::open(OpenRequest::Settings { section: None }, cx),
            "open logs its own failure",
        );
    });
    cx.on_action(|_: &OpenConsole, cx| {
        torchsnap_core::best_effort::discard(
            registry::open(OpenRequest::Console, cx),
            "open logs its own failure",
        );
    });
    cx.on_action(|_: &CheckForUpdates, cx| crate::update::check_for_updates(cx));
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
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use gpui::{Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div};

    use super::*;
    use crate::app_state::AppState;
    use crate::shell::spec::{Presentation, WindowSpec};
    use crate::test_support::update::{FakeUpdate, install_model};
    use torchsnap_core::updates::state::Phase;
    use torchsnap_platform::Platform;

    thread_local! {
        static OPENED: RefCell<Vec<OpenRequest>> = const { RefCell::new(Vec::new()) };
        static CLOSABLE: Cell<bool> = const { Cell::new(true) };
    }

    /// A settings window that can refuse to close.
    struct Probe;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl WindowSpec for Probe {
        const ID: WindowId = WindowId::Settings;
        const PRESENTATION: Presentation = Presentation::Activate;
        type Params = ();

        fn params(request: OpenRequest) -> Option<Self::Params> {
            matches!(request, OpenRequest::Settings { .. }).then_some(())
        }
        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }
        fn build(_: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
            Self
        }
        fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}
        fn may_close(&self, _: &App) -> bool {
            CLOSABLE.get()
        }
        fn snapshot(&self, _: &App) -> serde_json::Value {
            serde_json::Value::Null
        }
    }

    fn recording_openers(cx: &mut App) {
        OPENED.with_borrow_mut(Vec::clear);
        for id in [WindowId::Settings, WindowId::Console, WindowId::Update] {
            registry::register_opener(
                id,
                |request, _| {
                    OPENED.with_borrow_mut(|opened| opened.push(request));
                    Ok(())
                },
                cx,
            );
        }
    }

    fn opened() -> Vec<OpenRequest> {
        OPENED.with_borrow(Clone::clone)
    }

    #[gpui::test]
    fn every_app_action_has_a_handler(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(cx);
            for action in [
                &Quit as &dyn gpui::Action,
                &CloseWindow,
                &Minimize,
                &OpenLauncher,
                &OpenSettings,
                &ShowAbout,
                &OpenConsole,
                &CheckForUpdates,
                &HideApp,
                &HideOthers,
                &ShowAll,
            ] {
                assert!(cx.is_action_available(action), "{}", action.name());
            }
        });
    }

    #[gpui::test]
    fn the_open_actions_open_their_windows(cx: &mut TestAppContext) {
        cx.update(|cx| {
            recording_openers(cx);
            init(cx);
        });
        cx.update(|cx| {
            cx.dispatch_action(&OpenSettings);
            cx.dispatch_action(&OpenConsole);
        });
        cx.run_until_parked();
        assert_eq!(
            opened(),
            [
                OpenRequest::Settings { section: None },
                OpenRequest::Console
            ]
        );
    }

    thread_local! {
        static LAUNCHER_SHOWS: Cell<usize> = const { Cell::new(0) };
    }

    #[gpui::test]
    fn the_open_launcher_action_shows_the_launcher(cx: &mut TestAppContext) {
        LAUNCHER_SHOWS.set(0);
        cx.update(|cx| {
            fn nothing(_: &mut App) {}
            registry::register_launcher_control(
                registry::LauncherControl {
                    show: |_| LAUNCHER_SHOWS.set(LAUNCHER_SHOWS.get() + 1),
                    hide: nothing,
                    toggle: nothing,
                    dismiss: nothing,
                    set_query: |_, _| {},
                    status: |_| unreachable!("showing reads no status"),
                    snapshot: |_| unreachable!("showing takes no snapshot"),
                },
                cx,
            );
            init(cx);
            cx.dispatch_action(&OpenLauncher);
        });
        cx.run_until_parked();
        assert_eq!(LAUNCHER_SHOWS.get(), 1);
    }

    #[gpui::test]
    fn about_opens_settings_on_the_general_page(cx: &mut TestAppContext) {
        cx.update(|cx| {
            recording_openers(cx);
            init(cx);
            cx.dispatch_action(&ShowAbout);
        });
        cx.run_until_parked();
        assert_eq!(
            opened(),
            [OpenRequest::Settings {
                section: Some("general".to_owned())
            }]
        );
    }

    #[gpui::test]
    fn check_for_updates_starts_a_manual_check_and_opens_no_window_itself(cx: &mut TestAppContext) {
        let update = FakeUpdate::new(Phase::Idle);
        cx.update(|cx| {
            recording_openers(cx);
            install_model(&update, cx);
            init(cx);
            cx.dispatch_action(&CheckForUpdates);
        });
        cx.run_until_parked();
        assert_eq!(update.calls(), ["check Manual"]);
        assert!(opened().is_empty(), "the model asks for the window");
    }

    #[gpui::test]
    fn check_for_updates_without_an_update_model_does_nothing(cx: &mut TestAppContext) {
        cx.update(|cx| {
            recording_openers(cx);
            init(cx);
            cx.dispatch_action(&CheckForUpdates);
        });
        cx.run_until_parked();
        assert!(opened().is_empty());
    }

    #[gpui::test]
    fn quit_runs_the_shutdown_once(cx: &mut TestAppContext) {
        let ran = Rc::new(Cell::new(0));
        let counter = ran.clone();
        cx.update(|cx| {
            let mut state = AppState::new(Platform::unsupported());
            state.on_quit = Some(Box::new(move || counter.set(counter.get() + 1)));
            cx.set_global(state);
            init(cx);
            cx.dispatch_action(&Quit);
        });
        assert_eq!(ran.get(), 1);
    }

    #[gpui::test]
    fn close_window_closes_the_active_window(cx: &mut TestAppContext) {
        CLOSABLE.set(true);
        cx.update(|cx| {
            init(cx);
            registry::register::<Probe>(cx);
            registry::open(OpenRequest::Settings { section: None }, cx).expect("opens");
        });
        // GPUI reports a window as active once the platform's activation
        // callback ran.
        cx.run_until_parked();
        cx.update(|cx| {
            close_active_window(cx);
            assert!(!registry::is_open(WindowId::Settings, cx));
        });
    }

    #[gpui::test]
    fn close_window_leaves_a_window_that_refuses(cx: &mut TestAppContext) {
        CLOSABLE.set(false);
        cx.update(|cx| {
            registry::register::<Probe>(cx);
            registry::open(OpenRequest::Settings { section: None }, cx).expect("opens");
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(registry::active_window(cx), Some(WindowId::Settings));
            close_active_window(cx);
            assert!(registry::is_open(WindowId::Settings, cx));
        });
        CLOSABLE.set(true);
    }

    /// A launcher stand-in that is a plain activating window, so the test
    /// platform reports it active without a panel.
    struct LauncherProbe;

    impl Render for LauncherProbe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl WindowSpec for LauncherProbe {
        const ID: WindowId = WindowId::Launcher;
        const PRESENTATION: Presentation = Presentation::Activate;
        type Params = ();

        fn params(request: OpenRequest) -> Option<Self::Params> {
            matches!(request, OpenRequest::Launcher).then_some(())
        }
        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }
        fn build(_: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
            Self
        }
        fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}
        fn snapshot(&self, _: &App) -> serde_json::Value {
            serde_json::Value::Null
        }
    }

    thread_local! {
        static LAUNCHER_DISMISSES: Cell<usize> = const { Cell::new(0) };
    }

    fn open_active_launcher(cx: &mut TestAppContext) {
        cx.update(|cx| {
            registry::register::<LauncherProbe>(cx);
            registry::open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(registry::active_window(cx), Some(WindowId::Launcher));
        });
    }

    #[gpui::test]
    fn close_window_dismisses_the_launcher_instead_of_closing_it(cx: &mut TestAppContext) {
        LAUNCHER_DISMISSES.set(0);
        open_active_launcher(cx);
        cx.update(|cx| {
            fn nothing(_: &mut App) {}
            registry::register_launcher_control(
                registry::LauncherControl {
                    show: nothing,
                    hide: nothing,
                    toggle: nothing,
                    dismiss: |_| LAUNCHER_DISMISSES.set(LAUNCHER_DISMISSES.get() + 1),
                    set_query: |_, _| {},
                    status: |_| unreachable!("closing reads no status"),
                    snapshot: |_| unreachable!("closing takes no snapshot"),
                },
                cx,
            );
            close_active_window(cx);
            assert!(
                registry::is_open(WindowId::Launcher, cx),
                "the registry close was not taken"
            );
        });
        assert_eq!(LAUNCHER_DISMISSES.get(), 1);
    }

    #[gpui::test]
    fn close_window_on_a_launcher_without_a_control_does_nothing(cx: &mut TestAppContext) {
        open_active_launcher(cx);
        cx.update(|cx| {
            assert!(registry::launcher_control(cx).is_none());
            close_active_window(cx);
            assert!(registry::is_open(WindowId::Launcher, cx));
        });
    }

    #[gpui::test]
    fn close_and_minimize_without_a_registry_window_do_nothing(cx: &mut TestAppContext) {
        cx.update(|cx| {
            close_active_window(cx);
            minimize_active_window(cx);
        });
    }
}
