// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The welcome as the rest of the app sees it: opening it at start when
//! its revision was not seen, and finishing it.
//!
//! The welcome ends in two ways, both through here: the "Open the
//! launcher" link of the last page, and the launcher shortcut pressed
//! while that page shows. Finishing stores the update answer and the seen
//! revision, closes the window, shows the launcher and tells the update
//! schedule how long to wait before its first automatic check. Quitting
//! earlier stores nothing, so the welcome opens again at the next start.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global};
use serde_json::Value;
use torchsnap_core::welcome::{
    AUTOMATIC_CHECKS_KEY, Finish, SEEN_REVISION_KEY, WELCOME_REVISION, welcome_due,
};

use crate::app_state;
use crate::ports::welcome::WelcomePort;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};

/// Runs when the welcome finished, with how long the first automatic
/// update check waits. `None` means the user turned checks off.
type OnFinished = Rc<dyn Fn(Option<Duration>, &mut App)>;

struct Service {
    port: Arc<dyn WelcomePort>,
    on_finished: Option<OnFinished>,
    /// The welcome opened at start and has not finished yet.
    pending: bool,
}

impl Global for Service {}

/// Makes the welcome's port known to the window and to the launcher
/// shortcut's handler.
pub fn init(port: Arc<dyn WelcomePort>, cx: &mut App) {
    cx.set_global(Service {
        port,
        on_finished: None,
        pending: false,
    });
}

/// The port the window talks to. Panics before [`init`], when no welcome
/// window can exist.
pub fn port(cx: &App) -> Arc<dyn WelcomePort> {
    cx.global::<Service>().port.clone()
}

/// Opens the welcome window when its revision was not seen yet (start
/// step 21).
pub fn maybe_open(cx: &mut App) {
    let stored = app_state::models(cx)
        .settings
        .read(cx)
        .get_raw(SEEN_REVISION_KEY)
        .cloned();
    if !welcome_due(stored.as_ref()) {
        return;
    }
    // A refusal is logged by the registry. The welcome then stays unseen
    // and comes back at the next start.
    if registry::open(OpenRequest::Welcome, cx).is_ok() {
        cx.global_mut::<Service>().pending = true;
    }
}

/// Registers what runs when the welcome finishes. The update schedule
/// uses it to start its first automatic check.
pub fn on_finished(hook: impl Fn(Option<Duration>, &mut App) + 'static, cx: &mut App) {
    cx.global_mut::<Service>().on_finished = Some(Rc::new(hook));
}

/// Whether the welcome opened at start and is still open. The update
/// schedule holds its first check back while this is true.
pub fn is_pending(cx: &App) -> bool {
    cx.try_global::<Service>()
        .is_some_and(|service| service.pending)
}

/// Runs the finished hook, as finishing does.
fn announce(first_check: Option<Duration>, cx: &mut App) {
    let on_finished = {
        let service = cx.global_mut::<Service>();
        service.pending = false;
        service.on_finished.clone()
    };
    if let Some(on_finished) = on_finished {
        on_finished(first_check, cx);
    }
}

/// Marks the welcome as opened at start, for tests of what waits on it.
#[cfg(test)]
pub(crate) fn set_pending(cx: &mut App) {
    cx.global_mut::<Service>().pending = true;
}

/// Finishes without a window, for tests of what waits on the welcome.
#[cfg(test)]
pub(crate) fn announce_finished(first_check: Option<Duration>, cx: &mut App) {
    announce(first_check, cx);
}

/// The "Open the launcher" link. Returns whether the welcome finished:
/// it does not before the last page.
pub fn finish_from_link(cx: &mut App) -> bool {
    let finish = port(cx).finish();
    carry_out(finish, cx)
}

/// The launcher shortcut was pressed. Returns whether the press finished
/// the welcome, in which case it must not toggle the launcher too.
pub fn launcher_shortcut_pressed(cx: &mut App) -> bool {
    let Some(service) = cx.try_global::<Service>() else {
        return false;
    };
    let finish = service.port.launcher_shortcut_pressed();
    carry_out(finish, cx)
}

/// Does what finishing asks of the app, if `finish` is one. Returns
/// whether it was.
fn carry_out(finish: Option<Finish>, cx: &mut App) -> bool {
    let Some(finish) = finish else {
        return false;
    };

    // The answers go through the settings model, the one writer of
    // `settings.json`, so its mirror knows them. Flushing writes them now
    // instead of after the quiet period.
    let settings = app_state::models(cx).settings;
    settings.update(cx, |settings, cx| {
        settings.set_raw(
            AUTOMATIC_CHECKS_KEY,
            Value::Bool(finish.automatic_checks),
            cx,
        );
        settings.set_raw(SEEN_REVISION_KEY, Value::from(WELCOME_REVISION), cx);
        settings.flush(cx);
    });

    registry::force_close(WindowId::Welcome, cx);
    if let Some(launcher) = registry::launcher_control(cx) {
        (launcher.show)(cx);
    }

    announce(finish.first_check_delay(), cx);
    true
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{
        AppContext as _, Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div,
    };
    use serde_json::json;
    use torchsnap_platform::Platform;

    use super::*;
    use crate::app_state::{AppState, Models};
    use crate::models::launcher_session::LauncherSession;
    use crate::shell::registry::LauncherControl;
    use crate::shell::spec::{Presentation, WindowSpec};
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::welcome::FakeWelcome;

    /// A stand-in for the window, which refuses to close like the real
    /// one until its port says it may.
    struct Probe;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl WindowSpec for Probe {
        const ID: WindowId = WindowId::Welcome;
        const PRESENTATION: Presentation = Presentation::Activate;
        type Params = ();

        fn params(request: OpenRequest) -> Option<Self::Params> {
            matches!(request, OpenRequest::Welcome).then_some(())
        }
        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }
        fn build((): Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
            Probe
        }
        fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}
        fn may_close(&self, cx: &App) -> bool {
            port(cx).may_close()
        }
        fn snapshot(&self, _: &App) -> serde_json::Value {
            serde_json::Value::Null
        }
    }

    thread_local! {
        static LAUNCHER_SHOWN: Cell<usize> = const { Cell::new(0) };
        static FINISHED: RefCell<Vec<Option<Duration>>> = const { RefCell::new(Vec::new()) };
    }

    struct Rig {
        settings: Arc<FakeSettings>,
        port: Arc<FakeWelcome>,
    }

    /// The app over fakes, with the probe registered as the welcome
    /// window and a launcher that counts its shows.
    fn rig(stored: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
        LAUNCHER_SHOWN.set(0);
        FINISHED.take();
        let settings = FakeSettings::new(stored.iter().cloned());
        let port = FakeWelcome::new();
        let shared = settings.clone();
        let welcome_port: Arc<dyn WelcomePort> = port.clone();
        cx.update(move |cx| {
            let settings = settings_model(shared, cx);
            let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let mut state = AppState::new(Platform::unsupported());
            state.models = Some(Models {
                settings,
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
            init(welcome_port, cx);
            on_finished(
                |delay, _| FINISHED.with_borrow_mut(|seen| seen.push(delay)),
                cx,
            );
            registry::register::<Probe>(cx);
            registry::register_launcher_control(
                LauncherControl {
                    show: |_| LAUNCHER_SHOWN.set(LAUNCHER_SHOWN.get() + 1),
                    hide: |_| {},
                    toggle: |_| {},
                    dismiss: |_| {},
                    set_query: |_, _| {},
                    status: |_| unreachable!("the welcome reads no status"),
                    snapshot: |_| unreachable!("the welcome takes no snapshot"),
                },
                cx,
            );
        });
        Rig { settings, port }
    }

    fn is_open(cx: &mut TestAppContext) -> bool {
        cx.update(|cx| registry::is_open(WindowId::Welcome, cx))
    }

    // =========================================================
    // Opening at start
    // =========================================================

    #[gpui::test]
    fn a_first_start_opens_the_welcome(cx: &mut TestAppContext) {
        rig(&[], cx);
        cx.update(maybe_open);
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn an_older_revision_opens_the_welcome(cx: &mut TestAppContext) {
        rig(&[(SEEN_REVISION_KEY, json!(WELCOME_REVISION - 1))], cx);
        cx.update(maybe_open);
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn a_malformed_revision_counts_as_never_seen(cx: &mut TestAppContext) {
        rig(&[(SEEN_REVISION_KEY, json!("2"))], cx);
        cx.update(maybe_open);
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn the_current_revision_keeps_the_welcome_closed(cx: &mut TestAppContext) {
        rig(&[(SEEN_REVISION_KEY, json!(WELCOME_REVISION))], cx);
        cx.update(maybe_open);
        assert!(!is_open(cx));
        assert!(!cx.update(|cx| is_pending(cx)));
    }

    #[gpui::test]
    fn a_welcome_opened_at_start_is_pending_until_it_finishes(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        assert!(cx.update(|cx| is_pending(cx)));

        rig.port.ready_to_finish(true);
        assert!(cx.update(finish_from_link));
        assert!(!cx.update(|cx| is_pending(cx)));
    }

    #[gpui::test]
    fn show_welcome_reopens_a_window_that_finished(cx: &mut TestAppContext) {
        let rig = rig(&[(SEEN_REVISION_KEY, json!(WELCOME_REVISION))], cx);
        cx.update(|cx| registry::open(OpenRequest::Welcome, cx))
            .expect("opens");
        assert!(is_open(cx));

        rig.port.ready_to_finish(true);
        assert!(cx.update(finish_from_link));
        assert!(!is_open(cx));

        cx.update(|cx| registry::open(OpenRequest::Welcome, cx))
            .expect("opens again");
        assert!(is_open(cx));
    }

    // =========================================================
    // Finishing
    // =========================================================

    #[gpui::test]
    fn the_link_finishes_nothing_before_the_last_page(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);

        assert!(!cx.update(finish_from_link));
        cx.run_until_parked();

        assert!(is_open(cx));
        assert!(rig.settings.writes().is_empty());
        assert_eq!(LAUNCHER_SHOWN.get(), 0);
        assert!(FINISHED.with_borrow(Vec::is_empty));
    }

    #[gpui::test]
    fn the_link_stores_the_answers_closes_the_window_and_shows_the_launcher(
        cx: &mut TestAppContext,
    ) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        rig.port.ready_to_finish(false);

        assert!(cx.update(finish_from_link));
        cx.run_until_parked();

        assert_eq!(
            rig.settings.stored(AUTOMATIC_CHECKS_KEY),
            Some(json!(false))
        );
        assert_eq!(
            rig.settings.stored(SEEN_REVISION_KEY),
            Some(json!(WELCOME_REVISION))
        );
        assert!(!is_open(cx));
        assert_eq!(LAUNCHER_SHOWN.get(), 1);
    }

    #[gpui::test]
    fn the_launcher_shortcut_finishes_on_the_last_page_and_is_consumed(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        rig.port.ready_to_finish(true);

        assert!(cx.update(launcher_shortcut_pressed));
        cx.run_until_parked();

        assert_eq!(rig.settings.stored(AUTOMATIC_CHECKS_KEY), Some(json!(true)));
        assert_eq!(
            rig.settings.stored(SEEN_REVISION_KEY),
            Some(json!(WELCOME_REVISION))
        );
        assert!(!is_open(cx));
        assert_eq!(LAUNCHER_SHOWN.get(), 1);
        // The press that finished it is not a second one.
        assert!(!cx.update(launcher_shortcut_pressed));
    }

    #[gpui::test]
    fn the_launcher_shortcut_is_a_normal_press_before_the_last_page(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);

        assert!(!cx.update(launcher_shortcut_pressed));
        cx.run_until_parked();

        assert!(is_open(cx));
        assert!(rig.settings.writes().is_empty());
        assert_eq!(LAUNCHER_SHOWN.get(), 0);
    }

    #[gpui::test]
    fn the_launcher_shortcut_is_a_normal_press_after_going_back(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        rig.port.ready_to_finish(true);
        rig.port.not_ready();
        assert!(!cx.update(launcher_shortcut_pressed));
    }

    #[gpui::test]
    fn the_launcher_shortcut_is_a_normal_press_without_a_welcome(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(AppState::new(Platform::unsupported())));
        assert!(!cx.update(launcher_shortcut_pressed));
    }

    #[gpui::test]
    fn the_first_check_waits_sixty_seconds_when_checks_are_on(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        rig.port.ready_to_finish(true);
        assert!(cx.update(finish_from_link));
        assert_eq!(
            FINISHED.with_borrow(Clone::clone),
            [Some(Duration::from_secs(60))]
        );
    }

    #[gpui::test]
    fn no_first_check_is_scheduled_when_checks_are_off(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        rig.port.ready_to_finish(false);
        assert!(cx.update(finish_from_link));
        assert_eq!(FINISHED.with_borrow(Clone::clone), [None]);
    }

    // =========================================================
    // Closing and quitting
    // =========================================================

    #[gpui::test]
    fn the_window_refuses_to_close_before_it_finished(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        assert!(!cx.update(|cx| registry::close(WindowId::Welcome, cx)));

        rig.port.ready_to_finish(true);
        assert!(!cx.update(|cx| registry::close(WindowId::Welcome, cx)));
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn cmd_w_leaves_the_welcome_open(cx: &mut TestAppContext) {
        rig(&[], cx);
        cx.update(maybe_open);
        cx.run_until_parked();
        assert_eq!(
            cx.update(registry::active_window),
            Some(WindowId::Welcome),
            "the welcome is the active window, so Cmd+W reaches it"
        );
        cx.update(crate::actions::close_active_window);
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn quitting_stores_nothing_and_the_welcome_is_due_again(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(maybe_open);
        rig.port.ready_to_finish(true);

        cx.update(app_state::shutdown);
        cx.run_until_parked();

        assert!(rig.settings.writes().is_empty());
        assert_eq!(rig.settings.stored(SEEN_REVISION_KEY), None);
        assert!(welcome_due(rig.settings.stored(SEEN_REVISION_KEY).as_ref()));
    }
}
