// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `LoginItemModel`: whether Torchsnap launches at login, which lives in
//! the operating system and not in `settings.json`.
//!
//! The model reads the state once when it is built. A change shows at once
//! and goes back if the system refuses it, so the model never shows a state
//! the system does not have. Both calls run on the blocking pool.

use std::sync::Arc;
use torchsnap_core::error::SharedError;

use gpui::{Context, Global, Task};
use torchsnap_platform::{LoginItem, PlatformError};

use crate::bridge::call::BlockingPool;
use crate::bridge::main_thread::BridgeError;

/// Where the state stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The system has not answered yet.
    Reading,
    /// What the system has.
    Settled(bool),
    /// The wanted state, shown while the system changes.
    Changing(bool),
}

/// The pool the next [`LoginItemModel`] runs its calls on, in place of
/// core's. The shell's window tests have no core runtime.
pub struct PoolOverride(pub BlockingPool);

impl Global for PoolOverride {}

impl PoolOverride {
    /// Calls run on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_executor() -> Self {
        Self(BlockingPool::TestExecutor)
    }
}

pub struct LoginItemModel {
    port: Arc<dyn LoginItem>,
    pool: BlockingPool,
    state: State,
    error: Option<SharedError>,
    task: Option<Task<()>>,
}

impl LoginItemModel {
    pub fn new(port: Arc<dyn LoginItem>, cx: &mut Context<Self>) -> Self {
        let pool = cx
            .try_global::<PoolOverride>()
            .map_or(BlockingPool::Core, |over| over.0);
        Self::with_pool(port, pool, cx)
    }

    pub fn with_pool(port: Arc<dyn LoginItem>, pool: BlockingPool, cx: &mut Context<Self>) -> Self {
        let mut model = Self {
            port,
            pool,
            state: State::Reading,
            error: None,
            task: None,
        };
        model.read(cx);
        model
    }

    /// A model whose calls run on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn on_test_executor(port: Arc<dyn LoginItem>, cx: &mut Context<Self>) -> Self {
        Self::with_pool(port, BlockingPool::TestExecutor, cx)
    }

    /// Whether launch at login is on, or about to be.
    pub fn shown(&self) -> bool {
        matches!(self.state, State::Settled(true) | State::Changing(true))
    }

    /// Whether the system has not answered the first read yet.
    pub fn reading(&self) -> bool {
        matches!(self.state, State::Reading)
    }

    /// Whether a change can start: not while the system answers.
    pub fn ready(&self) -> bool {
        matches!(self.state, State::Settled(_))
    }

    /// Why the last change did not happen. The page words it.
    pub fn error(&self) -> Option<&SharedError> {
        self.error.as_ref()
    }

    /// The refusal of the last change as a sentence for the user, `None`
    /// while the last change worked or none was made.
    pub fn failure_sentence(&self) -> Option<String> {
        self.error
            .as_ref()
            .map(|error| format!("Launch at login could not be changed: {error}"))
    }

    /// When the system cannot say, the state is off and stays changeable,
    /// so the user can still turn launching at login on.
    fn read(&mut self, cx: &mut Context<Self>) {
        let port = self.port.clone();
        let job = self.pool.run(cx, move || port.is_enabled());
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                let enabled = flatten(result).unwrap_or_else(|error| {
                    log::error!("reading launch at login failed: {error:#}");
                    false
                });
                this.state = State::Settled(enabled);
                cx.notify();
            }));
        }));
        cx.notify();
    }

    /// Shows `enabled` at once and asks the system. Ignored while the
    /// system is still answering an earlier call.
    pub fn set(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let State::Settled(before) = self.state else {
            return;
        };
        self.state = State::Changing(enabled);
        self.error = None;
        let port = self.port.clone();
        let job = self.pool.run(cx, move || port.set_enabled(enabled));
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                match flatten(result) {
                    Ok(()) => this.state = State::Settled(enabled),
                    Err(error) => {
                        log::error!("changing launch at login failed: {error:#}");
                        this.state = State::Settled(before);
                        this.error = Some(SharedError::from(error));
                    }
                }
                cx.notify();
            }));
        }));
        cx.notify();
    }
}

/// A job's result with the bridge's failure folded into the call's own.
/// Neither gets a context: the page shows the chain, and its sentence
/// already says what was being changed.
fn flatten<T>(result: Result<Result<T, PlatformError>, BridgeError>) -> Result<T, anyhow::Error> {
    result
        .map_err(anyhow::Error::from)?
        .map_err(anyhow::Error::from)
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, TestAppContext};
    use torchsnap_core::error::find_source;
    use torchsnap_platform::fake::Fake;

    use super::*;

    fn model(fake: &Fake, cx: &mut TestAppContext) -> gpui::Entity<LoginItemModel> {
        let login_item = fake.platform().login_item;
        let model = cx.update(|cx| cx.new(|cx| LoginItemModel::on_test_executor(login_item, cx)));
        cx.run_until_parked();
        model
    }

    #[gpui::test]
    fn a_refused_change_keeps_the_platform_error_as_the_cause(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.fail("LoginItem::set_enabled");
        let model = model(&fake, cx);

        model.update(cx, |model, cx| model.set(true, cx));
        cx.run_until_parked();

        model.read_with(cx, |model, _| {
            let error = model.error().expect("the refusal is kept");
            assert!(find_source::<PlatformError>(&***error).is_some());
            assert!(error.to_string().starts_with("LoginItem::set_enabled"));
        });
    }

    #[gpui::test]
    fn a_refused_change_is_worded_for_the_user_until_the_next_change(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let model = model(&fake, cx);
        assert_eq!(
            model.read_with(cx, |model, _| model.failure_sentence()),
            None
        );

        fake.fail("LoginItem::set_enabled");
        model.update(cx, |model, cx| model.set(true, cx));
        cx.run_until_parked();
        let (sentence, error) = model.read_with(cx, |model, _| {
            (model.failure_sentence(), model.error().cloned())
        });
        let error = error.expect("the refusal is kept");
        assert_eq!(
            sentence,
            Some(format!("Launch at login could not be changed: {error}")),
            "the sentence the General page words the same way"
        );

        fake.state().failing.remove("LoginItem::set_enabled");
        model.update(cx, |model, cx| model.set(true, cx));
        cx.run_until_parked();
        assert_eq!(
            model.read_with(cx, |model, _| model.failure_sentence()),
            None
        );
    }

    #[test]
    fn a_bridge_failure_is_worded_not_dumped_as_debug() {
        let result: Result<Result<(), PlatformError>, BridgeError> = Err(BridgeError::Timeout);

        let error = flatten(result).expect_err("the bridge failed");

        assert_eq!(error.to_string(), "the app did not answer in time");
    }
}
