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
use torchsnap_base::error::SharedError;

use gpui::{Context, Task};
use torchsnap_platform::{LoginItem, PlatformError};

use crate::bridge::call::BlockingPool;
use crate::bridge::main_thread::BridgeError;
use crate::services::app_pool::AppPool;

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

pub struct LoginItemModel {
    port: Arc<dyn LoginItem>,
    pool: BlockingPool,
    state: State,
    error: Option<SharedError>,
    /// The first read. It goes with the model.
    read: Option<Task<()>>,
}

impl LoginItemModel {
    pub fn new(port: Arc<dyn LoginItem>, cx: &mut Context<Self>) -> Self {
        let pool = AppPool::of(cx);
        Self::with_pool(port, pool, cx)
    }

    pub fn with_pool(port: Arc<dyn LoginItem>, pool: BlockingPool, cx: &mut Context<Self>) -> Self {
        let mut model = Self {
            port,
            pool,
            state: State::Reading,
            error: None,
            read: None,
        };
        model.read(cx);
        model
    }

    /// A model whose calls run on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn on_test_executor(port: Arc<dyn LoginItem>, cx: &mut Context<Self>) -> Self {
        Self::with_pool(port, BlockingPool::TEST_EXECUTOR, cx)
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
        self.read = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                let enabled = flatten(result).unwrap_or_else(|error| {
                    log::error!(reason:% = format_args!("{error:#}"); "Could not read launch at login: {error:#}");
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
        // Detached, so that the change reaches the system also when Settings
        // closes before a thread takes the job.
        cx.spawn(async move |this, cx| {
            let result = job.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                match flatten(result) {
                    Ok(()) => this.state = State::Settled(enabled),
                    Err(error) => {
                        log::error!(reason:% = format_args!("{error:#}"); "Could not change launch at login: {error:#}");
                        this.state = State::Settled(before);
                        this.error = Some(SharedError::from(error));
                    }
                }
                cx.notify();
            }));
        })
        .detach();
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
#[path = "login_item_tests.rs"]
mod tests;
