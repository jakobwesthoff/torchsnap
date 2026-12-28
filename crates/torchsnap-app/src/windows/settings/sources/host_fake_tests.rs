// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::collections::VecDeque;

use futures::channel::oneshot;

use super::*;
use crate::windows::settings::page_view::{StatLine, stats_tree};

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
    /// The scripted lines, as the facts a host page shows them.
    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>> {
        let mut state = self.state.borrow_mut();
        state.calls.push(format!("stats {source}"));
        match state.stats.pop_front() {
            Some(reply) => {
                let lines = answer(reply, cx);
                cx.background_executor().spawn(async move {
                    lines.await.map(|lines| {
                        stats_tree(lines.iter().map(|line| (&line.label, &line.value)))
                    })
                })
            }
            None => Task::ready(Ok(stats_tree(Vec::<(&str, &str)>::new()))),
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
