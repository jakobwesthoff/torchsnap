// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Entity, TestAppContext};
use torchsnap_platform::fake::Fake;

use super::*;

struct Rig {
    model: Entity<WelcomeModel>,
    state: Arc<WelcomeState>,
    platform: Fake,
}

fn rig(stored_checks: Option<bool>, cx: &mut TestAppContext) -> Rig {
    rig_on(Fake::new(), stored_checks, cx)
}

fn rig_on(platform: Fake, stored_checks: Option<bool>, cx: &mut TestAppContext) -> Rig {
    cx.update(crate::test_support::app::on_test_executor);
    let state = Arc::<WelcomeState>::default();
    let (welcome_state, login_item) = (state.clone(), platform.platform().login_item);
    let model = cx.update(|cx| {
        cx.new(|cx| WelcomeModel::new(welcome_state, Some(login_item), stored_checks, cx))
    });
    cx.run_until_parked();
    Rig {
        model,
        state,
        platform,
    }
}

/// A login item whose calls panic. `is_enabled` answers off when
/// `panic_on_read` is false.
struct Exploding {
    panic_on_read: bool,
}

impl LoginItem for Exploding {
    fn is_enabled(&self) -> torchsnap_platform::PlatformResult<bool> {
        assert!(!self.panic_on_read, "the read exploded");
        Ok(false)
    }

    fn set_enabled(&self, _: bool) -> torchsnap_platform::PlatformResult<()> {
        panic!("the change exploded");
    }
}

/// A model whose login item calls run on GPUI's test executor.
fn built_on_the_test_executor(
    state: Arc<WelcomeState>,
    login_item: Arc<dyn LoginItem>,
    cx: &mut TestAppContext,
) -> Entity<WelcomeModel> {
    cx.update(|cx| {
        crate::test_support::app::on_test_executor(cx);
        cx.new(|cx| WelcomeModel::new(state, Some(login_item), None, cx))
    })
}

/// The read would fail on such a platform and log an error.
#[gpui::test]
fn without_a_login_item_nothing_is_read_or_changed(cx: &mut TestAppContext) {
    cx.update(crate::test_support::app::on_test_executor);
    let model = cx.update(|cx| cx.new(|cx| WelcomeModel::new(Arc::default(), None, None, cx)));
    cx.run_until_parked();

    model.update(cx, |model, cx| model.set_launch_at_login(true, cx));
    cx.run_until_parked();

    model.read_with(cx, |model, cx| {
        assert!(!model.has_login_item());
        assert_eq!(model.launch_at_login(cx), None);
        assert_eq!(model.login_error(cx), None);
    });
}

fn login_model(model: &WelcomeModel) -> &Entity<LoginItemModel> {
    model
        .login
        .as_ref()
        .expect("the model was built with a login item")
}

fn login(model: &Entity<WelcomeModel>, cx: &TestAppContext) -> Option<bool> {
    model.read_with(cx, |model, cx| model.launch_at_login(cx))
}

/// Waits until `ready` holds for the model, with the executor parked on
/// threads that are not its own.
async fn until(
    model: &Entity<WelcomeModel>,
    ready: impl Fn(&WelcomeModel, &App) -> bool + 'static,
    cx: &mut TestAppContext,
) {
    if model.read_with(cx, |model, cx| ready(model, cx)) {
        return;
    }
    let (sender, receiver) = futures::channel::oneshot::channel();
    let mut sender = Some(sender);
    let subscription = cx.update(|cx| {
        cx.observe(model, move |model, cx| {
            if ready(model.read(cx), cx)
                && let Some(sender) = sender.take()
            {
                torchsnap_base::best_effort::discard(sender.send(()), "the test is done");
            }
        })
    });
    receiver.await.expect("the model got there");
    drop(subscription);
}

#[gpui::test]
async fn a_panicking_login_item_read_counts_as_off(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let login_item = Arc::new(Exploding {
        panic_on_read: true,
    });
    let model = cx.update(|cx| {
        crate::test_support::app::on_core(cx);
        cx.new(|cx| WelcomeModel::new(Arc::default(), Some(login_item), None, cx))
    });

    cx.run_until_parked();
    until(&model, |model, cx| model.launch_at_login(cx).is_some(), cx).await;

    assert_eq!(login(&model, cx), Some(false));
}

#[gpui::test]
async fn a_panicking_login_item_change_puts_the_switch_back(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let login_item = Arc::new(Exploding {
        panic_on_read: false,
    });
    let model = cx.update(|cx| {
        crate::test_support::app::on_core(cx);
        cx.new(|cx| WelcomeModel::new(Arc::default(), Some(login_item), None, cx))
    });
    cx.run_until_parked();
    until(&model, |model, cx| model.launch_at_login(cx).is_some(), cx).await;

    model.update(cx, |model, cx| model.set_launch_at_login(true, cx));
    cx.run_until_parked();
    until(
        &model,
        |model, cx| login_model(model).read(cx).error().is_some(),
        cx,
    )
    .await;

    assert_eq!(login(&model, cx), Some(false));
    let error = model.read_with(cx, |model, cx| login_model(model).read(cx).error().cloned());
    assert_eq!(
        error.expect("the failure is kept").to_string(),
        "a background task failed"
    );
}

#[gpui::test]
fn a_toggle_while_a_change_runs_is_ignored(cx: &mut TestAppContext) {
    let rig = rig(None, cx);

    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(true, cx));
    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(false, cx));
    cx.run_until_parked();

    assert!(rig.platform.state().login_enabled);
    assert_eq!(login(&rig.model, cx), Some(true));
}

impl Rig {
    fn page(&self, cx: &mut TestAppContext) -> Page {
        self.model.read_with(cx, |model, _| model.page())
    }

    fn forward(&self, cx: &mut TestAppContext) {
        self.model.update(cx, |model, cx| model.forward(cx));
    }

    fn back(&self, cx: &mut TestAppContext) {
        self.model.update(cx, |model, cx| model.back(cx));
    }

    fn go_to(&self, page: Page, cx: &mut TestAppContext) {
        while self.page(cx) < page {
            self.forward(cx);
        }
    }
}

#[gpui::test]
fn a_login_item_that_cannot_be_read_counts_as_off_and_is_logged(cx: &mut TestAppContext) {
    let platform = Fake::new();
    platform.fail("LoginItem::is_enabled");

    let mut rig = None;
    let records = crate::test_support::log_capture::logged_during(|| {
        rig = Some(rig_on(platform, None, cx));
    });
    let rig = rig.expect("the rig was built");

    assert_eq!(
        rig.model
            .read_with(cx, |model, cx| model.launch_at_login(cx)),
        Some(false)
    );
    let error = records
        .iter()
        .find(|record| record.level == log::Level::Error)
        .unwrap_or_else(|| panic!("an error about the login item: {records:?}"));
    assert!(
        error
            .message
            .starts_with("reading launch at login failed: "),
        "{}",
        error.message
    );
}

// =========================================================
// Pages
// =========================================================

#[test]
fn the_pages_are_numbered_from_one_and_chained_both_ways() {
    let numbers: Vec<usize> = [Page::Welcome, Page::Shortcut, Page::Choices, Page::Done]
        .into_iter()
        .map(Page::number)
        .collect();
    assert_eq!(numbers, [1, 2, 3, 4]);
    assert_eq!(Page::COUNT, 4);
    assert_eq!(Page::Welcome.previous(), None);
    assert_eq!(Page::Done.next(), None);
    assert_eq!(Page::Choices.next(), Some(Page::Done));
    assert_eq!(Page::Choices.previous(), Some(Page::Shortcut));
}

#[gpui::test]
fn the_welcome_starts_on_its_first_page(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    assert_eq!(rig.page(cx), Page::Welcome);
}

#[gpui::test]
fn forward_walks_the_pages_and_stops_on_the_last(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    let mut seen = Vec::new();
    for _ in 0..5 {
        rig.forward(cx);
        seen.push(rig.page(cx));
    }
    assert_eq!(
        seen,
        [
            Page::Shortcut,
            Page::Choices,
            Page::Done,
            Page::Done,
            Page::Done
        ]
    );
}

#[gpui::test]
fn back_walks_the_pages_and_stops_on_the_first(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Done, cx);
    let mut seen = Vec::new();
    for _ in 0..4 {
        rig.back(cx);
        seen.push(rig.page(cx));
    }
    assert_eq!(
        seen,
        [Page::Choices, Page::Shortcut, Page::Welcome, Page::Welcome]
    );
}

// =========================================================
// Handshake with the welcome state
// =========================================================

/// The update answer the last page handed over, `None` while no last
/// page shows. Asking finishes the welcome, so a test asks once, last.
fn answer_handed_over(state: &WelcomeState) -> Option<bool> {
    state.finish().map(|finish| finish.automatic_checks)
}

#[gpui::test]
fn no_answer_is_handed_over_before_the_last_page(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Choices, cx);
    assert_eq!(answer_handed_over(&rig.state), None);
}

#[gpui::test]
fn reaching_the_last_page_hands_over_the_update_answer(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Choices, cx);
    rig.model
        .update(cx, |model, cx| model.set_automatic_checks(false, cx));
    rig.forward(cx);
    assert_eq!(answer_handed_over(&rig.state), Some(false));
}

#[gpui::test]
fn going_back_from_the_last_page_withdraws_the_answer(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Done, cx);
    rig.back(cx);
    assert_eq!(answer_handed_over(&rig.state), None);
}

#[gpui::test]
fn going_back_from_an_earlier_page_withdraws_nothing(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Choices, cx);
    rig.back(cx);
    rig.back(cx);
    assert_eq!(answer_handed_over(&rig.state), None);
}

#[gpui::test]
fn the_last_answer_counts_after_a_round_trip(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Done, cx);
    rig.back(cx);
    rig.model
        .update(cx, |model, cx| model.set_automatic_checks(false, cx));
    rig.forward(cx);
    assert_eq!(answer_handed_over(&rig.state), Some(false));
}

#[gpui::test]
fn forward_on_the_last_page_keeps_the_answer_handed_over(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.go_to(Page::Done, cx);
    rig.forward(cx);
    assert_eq!(answer_handed_over(&rig.state), Some(true));
}

#[gpui::test]
fn dropping_the_model_resets_the_state_for_a_reopened_window(cx: &mut TestAppContext) {
    let Rig { model, state, .. } = rig(None, cx);
    state.ready_to_finish(true);
    drop(model);
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(answer_handed_over(&state), None);
}

// =========================================================
// The answers of the third page
// =========================================================

#[gpui::test]
fn automatic_checks_start_on_for_someone_never_asked(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    assert!(rig.model.read_with(cx, |model, _| model.automatic_checks()));
}

#[gpui::test]
fn a_stored_answer_prefills_automatic_checks(cx: &mut TestAppContext) {
    let off = rig(Some(false), cx);
    assert!(!off.model.read_with(cx, |model, _| model.automatic_checks()));
    let on = rig(Some(true), cx);
    assert!(on.model.read_with(cx, |model, _| model.automatic_checks()));
}

#[gpui::test]
fn a_refused_change_leaves_a_reason_that_the_next_change_clears(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    let reason = |cx: &TestAppContext| rig.model.read_with(cx, |model, cx| model.login_error(cx));
    assert_eq!(reason(cx), None);

    rig.platform.fail("LoginItem::set_enabled");
    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(true, cx));
    cx.run_until_parked();
    assert!(
        reason(cx).is_some_and(|text| text.starts_with("Launch at login could not be changed: "))
    );

    rig.platform
        .state()
        .failing
        .remove("LoginItem::set_enabled");
    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(true, cx));
    cx.run_until_parked();
    assert_eq!(reason(cx), None);
}

#[gpui::test]
fn launch_at_login_is_unknown_until_the_login_item_answers(cx: &mut TestAppContext) {
    let state = Arc::<WelcomeState>::default();
    let platform = Fake::new();
    let login_item = platform.platform().login_item;
    let model = built_on_the_test_executor(state, login_item, cx);
    assert_eq!(
        model.read_with(cx, |model, cx| model.launch_at_login(cx)),
        None
    );
    cx.run_until_parked();
    assert_eq!(
        model.read_with(cx, |model, cx| model.launch_at_login(cx)),
        Some(false)
    );
}

#[gpui::test]
fn launch_at_login_shows_the_state_of_the_login_item(cx: &mut TestAppContext) {
    let platform = Fake::new();
    platform.state().login_enabled = true;
    let state = Arc::<WelcomeState>::default();
    let login_item = platform.platform().login_item;
    let model = built_on_the_test_executor(state, login_item, cx);
    cx.run_until_parked();
    assert_eq!(
        model.read_with(cx, |model, cx| model.launch_at_login(cx)),
        Some(true)
    );
}

#[gpui::test]
fn a_login_item_that_cannot_be_read_counts_as_off(cx: &mut TestAppContext) {
    let platform = Fake::new();
    platform.state().failing.insert("LoginItem::is_enabled");
    let state = Arc::<WelcomeState>::default();
    let login_item = platform.platform().login_item;
    let model = built_on_the_test_executor(state, login_item, cx);
    cx.run_until_parked();
    assert_eq!(
        model.read_with(cx, |model, cx| model.launch_at_login(cx)),
        Some(false)
    );
}

#[gpui::test]
fn switching_launch_at_login_shows_at_once_and_reaches_the_login_item(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(true, cx));
    assert_eq!(
        rig.model
            .read_with(cx, |model, cx| model.launch_at_login(cx)),
        Some(true),
        "shown before the login item answered"
    );
    cx.run_until_parked();
    assert!(rig.platform.state().login_enabled);

    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(false, cx));
    cx.run_until_parked();
    assert!(!rig.platform.state().login_enabled);
}

#[gpui::test]
fn a_refused_change_puts_the_switch_back_to_where_it_was(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.platform
        .state()
        .failing
        .insert("LoginItem::set_enabled");
    rig.model
        .update(cx, |model, cx| model.set_launch_at_login(true, cx));
    cx.run_until_parked();
    assert_eq!(
        rig.model
            .read_with(cx, |model, cx| model.launch_at_login(cx)),
        Some(false)
    );
}

#[gpui::test]
fn switching_checks_changes_only_the_model(cx: &mut TestAppContext) {
    let rig = rig(None, cx);
    rig.model
        .update(cx, |model, cx| model.set_automatic_checks(false, cx));
    assert!(!rig.model.read_with(cx, |model, _| model.automatic_checks()));
    assert_eq!(answer_handed_over(&rig.state), None);
}
