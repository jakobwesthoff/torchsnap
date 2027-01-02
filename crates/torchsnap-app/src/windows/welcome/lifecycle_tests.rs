// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{
    AppContext as _, Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div,
};
use serde_json::json;
use torchsnap_platform::Platform;

use super::*;
use crate::app::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::shell::registry::LauncherControl;
use crate::shell::spec::{Presentation, WindowSpec};
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};

/// A stand-in for the window, which refuses to close like the real
/// one until its state says it may.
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
        state(cx).may_close()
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
    state: Arc<WelcomeState>,
}

/// The app over fakes, with the probe registered as the welcome
/// window and a launcher that counts its shows.
fn rig(stored: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
    LAUNCHER_SHOWN.set(0);
    FINISHED.take();
    let settings = FakeSettings::new(stored.iter().cloned());
    let state = Arc::<WelcomeState>::default();
    let shared = settings.clone();
    let welcome_state = state.clone();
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
        init(welcome_state, cx);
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
    Rig { settings, state }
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
    cx.run_until_parked();
    assert!(is_open(cx));
}

#[gpui::test]
fn an_older_revision_opens_the_welcome(cx: &mut TestAppContext) {
    rig(
        &[(WelcomeSeenRevision::KEY, json!(WELCOME_REVISION - 1))],
        cx,
    );
    cx.update(maybe_open);
    cx.run_until_parked();
    assert!(is_open(cx));
}

#[gpui::test]
fn a_malformed_revision_counts_as_never_seen(cx: &mut TestAppContext) {
    rig(&[(WelcomeSeenRevision::KEY, json!("2"))], cx);
    cx.update(maybe_open);
    cx.run_until_parked();
    assert!(is_open(cx));
}

#[gpui::test]
fn the_current_revision_keeps_the_welcome_closed(cx: &mut TestAppContext) {
    rig(&[(WelcomeSeenRevision::KEY, json!(WELCOME_REVISION))], cx);
    cx.update(maybe_open);
    assert!(!is_open(cx));
    assert!(!cx.update(|cx| is_pending(cx)));
}

#[gpui::test]
fn a_welcome_opened_at_start_is_pending_until_it_finishes(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    cx.update(maybe_open);
    assert!(cx.update(|cx| is_pending(cx)));

    rig.state.ready_to_finish(true);
    assert!(cx.update(finish_from_link));
    assert!(!cx.update(|cx| is_pending(cx)));
}

#[gpui::test]
fn show_welcome_reopens_a_window_that_finished(cx: &mut TestAppContext) {
    let rig = rig(&[(WelcomeSeenRevision::KEY, json!(WELCOME_REVISION))], cx);
    crate::shell::testing::open(OpenRequest::Welcome, cx).expect("opens");
    assert!(is_open(cx));

    rig.state.ready_to_finish(true);
    assert!(cx.update(finish_from_link));
    assert!(!is_open(cx));

    crate::shell::testing::open(OpenRequest::Welcome, cx).expect("opens again");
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
fn the_link_stores_the_answers_closes_the_window_and_shows_the_launcher(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    cx.update(maybe_open);
    rig.state.ready_to_finish(false);

    assert!(cx.update(finish_from_link));
    cx.run_until_parked();

    assert_eq!(
        rig.settings.stored(UpdatesAutomaticChecks::KEY),
        Some(json!(false))
    );
    assert_eq!(
        rig.settings.stored(WelcomeSeenRevision::KEY),
        Some(json!(WELCOME_REVISION))
    );
    assert!(!is_open(cx));
    assert_eq!(LAUNCHER_SHOWN.get(), 1);
}

#[gpui::test]
fn the_launcher_shortcut_finishes_on_the_last_page_and_is_consumed(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    cx.update(maybe_open);
    rig.state.ready_to_finish(true);

    assert!(cx.update(launcher_shortcut_pressed));
    cx.run_until_parked();

    assert_eq!(
        rig.settings.stored(UpdatesAutomaticChecks::KEY),
        Some(json!(true))
    );
    assert_eq!(
        rig.settings.stored(WelcomeSeenRevision::KEY),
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
    rig.state.ready_to_finish(true);
    rig.state.not_ready();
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
    rig.state.ready_to_finish(true);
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
    rig.state.ready_to_finish(false);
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
    cx.run_until_parked();
    assert!(!cx.update(|cx| registry::close(WindowId::Welcome, cx)));

    rig.state.ready_to_finish(true);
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
    cx.update(crate::app::actions::close_active_window);
    assert!(is_open(cx));
}

#[gpui::test]
fn quitting_stores_nothing_and_the_welcome_is_due_again(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    cx.update(maybe_open);
    rig.state.ready_to_finish(true);

    cx.update(app_state::shutdown);
    cx.run_until_parked();

    assert!(rig.settings.writes().is_empty());
    assert_eq!(rig.settings.stored(WelcomeSeenRevision::KEY), None);
    assert!(welcome_due(
        rig.settings.stored(WelcomeSeenRevision::KEY).as_ref()
    ));
}
