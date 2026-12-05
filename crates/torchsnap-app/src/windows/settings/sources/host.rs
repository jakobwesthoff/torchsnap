// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `HostSource`: the source of the host's own pages. Keys are settings
//! keys as stored; stats and actions go to whatever answers
//! [`HostCalls`].

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, Entity, Subscription, Task};
use serde_json::Value;

use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, StatLine};

/// What a host page's `stats` and `action` items name: core calls such
/// as clearing the frecency history. The maintenance model answers them.
pub trait HostCalls {
    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>>;
    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>>;
}

pub struct HostSource {
    settings: Entity<SettingsModel>,
    calls: Rc<dyn HostCalls>,
    defaults: HashMap<String, Value>,
}

impl HostSource {
    pub fn new(settings: Entity<SettingsModel>, calls: Rc<dyn HostCalls>) -> Self {
        Self {
            settings,
            calls,
            defaults: HashMap::new(),
        }
    }

    /// Answers a key that is missing or holds the wrong type with
    /// `defaults`, which is what the host does for its own keys.
    #[must_use]
    pub fn with_defaults(mut self, defaults: HashMap<String, Value>) -> Self {
        self.defaults = defaults;
        self
    }
}

impl PageSource for HostSource {
    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.settings.read(cx).get_raw(key).cloned()
    }

    fn default_value(&self, key: &str, _cx: &App) -> Option<Value> {
        self.defaults.get(key).cloned()
    }

    fn set_value(&self, key: &str, value: Value, cx: &mut App) {
        self.settings
            .update(cx, |settings, cx| settings.set_raw(key, value, cx));
    }

    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>> {
        self.calls.stats(source, cx)
    }

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        self.calls.run(action, cx)
    }

    fn enabled(&self, _cx: &App) -> bool {
        true
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        cx.observe(&self.settings, move |_, cx| on_change(cx))
    }
}

/// A scripted `HostCalls` for the tests of views over a `HostSource`.
#[cfg(test)]
pub(crate) mod fake {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use futures::channel::oneshot;

    use super::*;

    /// What a scripted call answers: at once, or when the test sends it.
    enum Reply<T> {
        Ready(Result<T, PortError>),
        Held(oneshot::Receiver<Result<T, PortError>>),
    }

    #[derive(Default)]
    struct State {
        stats: VecDeque<Reply<Vec<StatLine>>>,
        runs: VecDeque<Reply<ActionOutcome>>,
        calls: Vec<String>,
    }

    #[derive(Default)]
    pub struct FakeHostCalls {
        state: RefCell<State>,
    }

    impl FakeHostCalls {
        pub fn new() -> Rc<Self> {
            Rc::default()
        }

        /// Every call so far, as `stats <source>` or `run <action>`.
        pub fn calls(&self) -> Vec<String> {
            self.state.borrow().calls.clone()
        }

        /// The answer of the next `stats` call; later calls answer with
        /// no rows.
        pub fn script_stats(&self, answer: Result<Vec<StatLine>, PortError>) {
            self.state
                .borrow_mut()
                .stats
                .push_back(Reply::Ready(answer));
        }

        /// The next `stats` call waits for the returned sender.
        pub fn hold_stats(&self) -> oneshot::Sender<Result<Vec<StatLine>, PortError>> {
            let (sender, receiver) = oneshot::channel();
            self.state
                .borrow_mut()
                .stats
                .push_back(Reply::Held(receiver));
            sender
        }

        pub fn script_run(&self, answer: Result<ActionOutcome, PortError>) {
            self.state.borrow_mut().runs.push_back(Reply::Ready(answer));
        }

        /// The next `run` call waits for the returned sender.
        pub fn hold_run(&self) -> oneshot::Sender<Result<ActionOutcome, PortError>> {
            let (sender, receiver) = oneshot::channel();
            self.state
                .borrow_mut()
                .runs
                .push_back(Reply::Held(receiver));
            sender
        }
    }

    fn answer<T: Send + 'static>(reply: Reply<T>, cx: &App) -> Task<Result<T, PortError>> {
        match reply {
            Reply::Ready(result) => Task::ready(result),
            Reply::Held(receiver) => cx.background_executor().spawn(async move {
                receiver
                    .await
                    .unwrap_or_else(|_| Err(PortError::new("the sender went away")))
            }),
        }
    }

    impl HostCalls for FakeHostCalls {
        fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>> {
            let mut state = self.state.borrow_mut();
            state.calls.push(format!("stats {source}"));
            match state.stats.pop_front() {
                Some(reply) => answer(reply, cx),
                None => Task::ready(Ok(Vec::new())),
            }
        }

        fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
            let mut state = self.state.borrow_mut();
            state.calls.push(format!("run {action}"));
            match state.runs.pop_front() {
                Some(reply) => answer(reply, cx),
                None => Task::ready(Ok(ActionOutcome::default())),
            }
        }
    }
}
