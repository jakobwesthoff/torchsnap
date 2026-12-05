// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `WelcomeModel`: which page the welcome shows and the two answers of
//! its third page, over `WelcomePort` and the platform's login item,
//! which `LoginItemModel` keeps.
//!
//! Every page is prefilled, so going forward through all of them is a
//! valid way through. The last page hands the update answer to the port,
//! which stores nothing: the answer is written when the welcome finishes.

use gpui::{App, AppContext as _, Context, Entity, Subscription};
use std::sync::Arc;
use torchsnap_platform::LoginItem;

use crate::models::login_item::LoginItemModel;
use crate::ports::welcome::WelcomePort;

/// The four pages, in the order the user meets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Page {
    Welcome,
    Shortcut,
    Choices,
    Done,
}

impl Page {
    pub const COUNT: usize = 4;

    /// The page's place from 1, as the dots and the snapshot count it.
    pub fn number(self) -> usize {
        self as usize + 1
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::Shortcut),
            Self::Shortcut => Some(Self::Choices),
            Self::Choices => Some(Self::Done),
            Self::Done => None,
        }
    }

    pub fn previous(self) -> Option<Self> {
        match self {
            Self::Welcome => None,
            Self::Shortcut => Some(Self::Welcome),
            Self::Choices => Some(Self::Shortcut),
            Self::Done => Some(Self::Choices),
        }
    }
}

pub struct WelcomeModel {
    port: Arc<dyn WelcomePort>,
    login: Entity<LoginItemModel>,
    page: Page,
    automatic_checks: bool,
    /// Set when the shortcut page was entered to choose another shortcut,
    /// until the window has moved focus there.
    change_shortcut_requested: bool,
    _login_changes: Subscription,
}

impl WelcomeModel {
    /// A model on the first page. `stored_checks` is the answer the user
    /// gave before, if any; someone never asked starts with checks on.
    pub fn new(
        port: Arc<dyn WelcomePort>,
        login_item: Arc<dyn LoginItem>,
        stored_checks: Option<bool>,
        cx: &mut Context<Self>,
    ) -> Self {
        let login = cx.new(|cx| LoginItemModel::new(login_item, cx));
        let login_changes = cx.observe(&login, |_, _, cx| cx.notify());
        Self {
            port,
            login,
            page: Page::Welcome,
            automatic_checks: stored_checks.unwrap_or(true),
            change_shortcut_requested: false,
            _login_changes: login_changes,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn automatic_checks(&self) -> bool {
        self.automatic_checks
    }

    /// What the switch shows, `None` until the login item has answered.
    pub fn launch_at_login(&self, cx: &App) -> Option<bool> {
        let login = self.login.read(cx);
        (!login.reading()).then(|| login.shown())
    }

    /// Why macOS refused the last change of launch at login, worded for
    /// the page.
    pub fn login_error(&self, cx: &App) -> Option<String> {
        self.login.read(cx).failure_sentence()
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.page.next() {
            self.show(next, cx);
        }
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.page.previous() {
            self.show(previous, cx);
        }
    }

    /// Leaves the last page for the shortcut page, because the launcher
    /// shortcut does not work. The window puts focus on the recorder's
    /// Change button then, see [`Self::take_change_shortcut_request`].
    pub fn back_to_shortcut(&mut self, cx: &mut Context<Self>) {
        self.change_shortcut_requested = true;
        self.show(Page::Shortcut, cx);
    }

    /// Whether the shortcut page was entered by [`Self::back_to_shortcut`]
    /// and focus has not moved there yet. Reading it clears it.
    pub fn take_change_shortcut_request(&mut self) -> bool {
        std::mem::take(&mut self.change_shortcut_requested)
    }

    /// Moves to `page`. The port knows whether the last page shows: it
    /// finishes the welcome only then.
    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        let was_last = self.page == Page::Done;
        self.page = page;
        match (was_last, page == Page::Done) {
            (false, true) => self.port.ready_to_finish(self.automatic_checks),
            (true, false) => self.port.not_ready(),
            _ => {}
        }
        cx.notify();
    }

    /// The answer is kept here until the last page hands it over.
    pub fn set_automatic_checks(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.automatic_checks = enabled;
        cx.notify();
    }

    /// Shows the new state at once and asks the login item. A change that
    /// starts while another runs is refused, and a refusal of the system
    /// puts the switch back.
    pub fn set_launch_at_login(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.login.update(cx, |login, cx| login.set(enabled, cx));
    }
}

impl Drop for WelcomeModel {
    /// The window is gone; a reopened one starts over.
    fn drop(&mut self) {
        self.port.closed();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext};
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::test_support::welcome::{Call, FakeWelcome};

    struct Rig {
        model: Entity<WelcomeModel>,
        port: Arc<FakeWelcome>,
        platform: Fake,
    }

    fn rig(stored_checks: Option<bool>, cx: &mut TestAppContext) -> Rig {
        rig_on(Fake::new(), stored_checks, cx)
    }

    fn rig_on(platform: Fake, stored_checks: Option<bool>, cx: &mut TestAppContext) -> Rig {
        cx.update(|cx| cx.set_global(crate::models::login_item::PoolOverride::test_executor()));
        let port = FakeWelcome::new();
        let (welcome_port, login_item) = (port.clone(), platform.platform().login_item);
        let model = cx.update(|cx| {
            cx.new(|cx| WelcomeModel::new(welcome_port, login_item, stored_checks, cx))
        });
        cx.run_until_parked();
        Rig {
            model,
            port,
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
        port: Arc<FakeWelcome>,
        login_item: Arc<dyn LoginItem>,
        cx: &mut TestAppContext,
    ) -> Entity<WelcomeModel> {
        cx.update(|cx| {
            cx.set_global(crate::models::login_item::PoolOverride::test_executor());
            cx.new(|cx| WelcomeModel::new(port, login_item, None, cx))
        })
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
                    torchsnap_core::best_effort::discard(sender.send(()), "the test is done");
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
        let model = cx
            .update(|cx| cx.new(|cx| WelcomeModel::new(FakeWelcome::new(), login_item, None, cx)));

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
        let model = cx
            .update(|cx| cx.new(|cx| WelcomeModel::new(FakeWelcome::new(), login_item, None, cx)));
        cx.run_until_parked();
        until(&model, |model, cx| model.launch_at_login(cx).is_some(), cx).await;

        model.update(cx, |model, cx| model.set_launch_at_login(true, cx));
        cx.run_until_parked();
        until(
            &model,
            |model, cx| model.login.read(cx).error().is_some(),
            cx,
        )
        .await;

        assert_eq!(login(&model, cx), Some(false));
        let error = model.read_with(cx, |model, cx| model.login.read(cx).error().cloned());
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
    // Handshake with the port
    // =========================================================

    #[gpui::test]
    fn no_answer_is_handed_over_before_the_last_page(cx: &mut TestAppContext) {
        let rig = rig(None, cx);
        rig.go_to(Page::Choices, cx);
        assert_eq!(rig.port.calls(), []);
    }

    #[gpui::test]
    fn reaching_the_last_page_hands_over_the_update_answer(cx: &mut TestAppContext) {
        let rig = rig(None, cx);
        rig.go_to(Page::Choices, cx);
        rig.model
            .update(cx, |model, cx| model.set_automatic_checks(false, cx));
        rig.forward(cx);
        assert_eq!(rig.port.calls(), [Call::ReadyToFinish(false)]);
    }

    #[gpui::test]
    fn going_back_from_the_last_page_withdraws_the_answer(cx: &mut TestAppContext) {
        let rig = rig(None, cx);
        rig.go_to(Page::Done, cx);
        rig.back(cx);
        assert_eq!(
            rig.port.calls(),
            [Call::ReadyToFinish(true), Call::NotReady]
        );
        assert_eq!(rig.port.finish(), None);
    }

    #[gpui::test]
    fn going_back_from_an_earlier_page_withdraws_nothing(cx: &mut TestAppContext) {
        let rig = rig(None, cx);
        rig.go_to(Page::Choices, cx);
        rig.back(cx);
        rig.back(cx);
        assert_eq!(rig.port.calls(), []);
    }

    #[gpui::test]
    fn the_last_answer_counts_after_a_round_trip(cx: &mut TestAppContext) {
        let rig = rig(None, cx);
        rig.go_to(Page::Done, cx);
        rig.back(cx);
        rig.model
            .update(cx, |model, cx| model.set_automatic_checks(false, cx));
        rig.forward(cx);
        assert_eq!(rig.port.calls().last(), Some(&Call::ReadyToFinish(false)));
    }

    #[gpui::test]
    fn forward_on_the_last_page_hands_over_nothing_again(cx: &mut TestAppContext) {
        let rig = rig(None, cx);
        rig.go_to(Page::Done, cx);
        rig.forward(cx);
        assert_eq!(rig.port.calls(), [Call::ReadyToFinish(true)]);
    }

    #[gpui::test]
    fn dropping_the_model_tells_the_port_the_window_is_gone(cx: &mut TestAppContext) {
        let Rig { model, port, .. } = rig(None, cx);
        drop(model);
        cx.update(|_| {});
        cx.run_until_parked();
        assert_eq!(port.calls(), [Call::Closed]);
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
        let reason =
            |cx: &TestAppContext| rig.model.read_with(cx, |model, cx| model.login_error(cx));
        assert_eq!(reason(cx), None);

        rig.platform.fail("LoginItem::set_enabled");
        rig.model
            .update(cx, |model, cx| model.set_launch_at_login(true, cx));
        cx.run_until_parked();
        assert!(
            reason(cx)
                .is_some_and(|text| text.starts_with("Launch at login could not be changed: "))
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
        let port = FakeWelcome::new();
        let platform = Fake::new();
        let login_item = platform.platform().login_item;
        let model = built_on_the_test_executor(port, login_item, cx);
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
        let port = FakeWelcome::new();
        let login_item = platform.platform().login_item;
        let model = built_on_the_test_executor(port, login_item, cx);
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
        let port = FakeWelcome::new();
        let login_item = platform.platform().login_item;
        let model = built_on_the_test_executor(port, login_item, cx);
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
        assert_eq!(rig.port.calls(), []);
    }
}
