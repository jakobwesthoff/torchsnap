// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div};

use super::*;
use crate::app_state::AppState;
use crate::shell::spec::{Presentation, WindowSpec};
use crate::test_support::update::{FakeUpdate, install_model};
use torchsnap_platform::Platform;
use torchsnap_updates::state::Phase;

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
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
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
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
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
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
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
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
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
