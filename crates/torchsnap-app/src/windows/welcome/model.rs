// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `WelcomeModel`: which page the welcome shows and the two answers of
//! its third page, over core's `WelcomeState` and the platform's login item,
//! which `LoginItemModel` keeps. A platform without a login item leaves
//! only the update answer.
//!
//! Every page is prefilled, so going forward through all of them is a
//! valid way through. The last page hands the update answer to the state,
//! which stores nothing: the answer is written when the welcome finishes.

use gpui::{App, AppContext as _, Context, Entity, Subscription};
use std::sync::Arc;
use torchsnap_platform::LoginItem;
use torchsnap_updates::welcome::WelcomeState;

use crate::models::login_item::LoginItemModel;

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
    state: Arc<WelcomeState>,
    /// `None` where the platform has no login item, which then is never
    /// read: the read would fail and log an error.
    login: Option<Entity<LoginItemModel>>,
    page: Page,
    automatic_checks: bool,
    /// Set when the shortcut page was entered to choose another shortcut,
    /// until the window has moved focus there.
    change_shortcut_requested: bool,
    _login_changes: Option<Subscription>,
}

impl WelcomeModel {
    /// A model on the first page. `stored_checks` is the answer the user
    /// gave before, if any; someone never asked starts with checks on.
    pub fn new(
        state: Arc<WelcomeState>,
        login_item: Option<Arc<dyn LoginItem>>,
        stored_checks: Option<bool>,
        cx: &mut Context<Self>,
    ) -> Self {
        let login = login_item.map(|login_item| cx.new(|cx| LoginItemModel::new(login_item, cx)));
        let login_changes = login
            .as_ref()
            .map(|login| cx.observe(login, |_, _, cx| cx.notify()));
        Self {
            state,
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

    /// Whether the platform has a login item, and the page its switch.
    pub fn has_login_item(&self) -> bool {
        self.login.is_some()
    }

    /// What the switch shows, `None` until the login item has answered
    /// and where there is none.
    pub fn launch_at_login(&self, cx: &App) -> Option<bool> {
        let login = self.login.as_ref()?.read(cx);
        (!login.reading()).then(|| login.shown())
    }

    /// Why macOS refused the last change of launch at login, worded for
    /// the page.
    pub fn login_error(&self, cx: &App) -> Option<String> {
        self.login.as_ref()?.read(cx).failure_sentence()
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

    /// Moves to `page`. The state knows whether the last page shows: it
    /// finishes the welcome only then.
    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        let was_last = self.page == Page::Done;
        self.page = page;
        match (was_last, page == Page::Done) {
            (false, true) => self.state.ready_to_finish(self.automatic_checks),
            (true, false) => self.state.not_ready(),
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
        if let Some(login) = &self.login {
            login.update(cx, |login, cx| login.set(enabled, cx));
        }
    }
}

impl Drop for WelcomeModel {
    /// The window is gone; a reopened one starts over.
    fn drop(&mut self) {
        self.state.closed();
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
