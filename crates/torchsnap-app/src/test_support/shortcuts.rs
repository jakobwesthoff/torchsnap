// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeShortcuts`: a scripted `ShortcutsPort`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::stream::BoxStream;
use gpui::{App, AppContext as _, Entity};
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

use crate::models::shortcuts::ShortcutsModel;
use crate::ports::shortcuts::ShortcutsPort;

type Hook = Box<dyn FnOnce(&FakeShortcuts) + Send>;

#[derive(Default)]
struct State {
    problems: BTreeMap<String, ShortcutProblem>,
    /// How many times `problems` was called.
    reads: usize,
    /// How many times `reregister` was called.
    reregisters: usize,
    /// The gadget and the shortcut of each `trigger` call.
    triggered: Vec<(String, String)>,
    after_next_read: Option<Hook>,
    subscribers: Vec<mpsc::UnboundedSender<()>>,
}

#[derive(Default)]
pub struct FakeShortcuts {
    state: Mutex<State>,
}

impl FakeShortcuts {
    pub fn new(problems: impl IntoIterator<Item = (&'static str, ShortcutProblem)>) -> Arc<Self> {
        let fake = Self::default();
        fake.lock().problems = problems
            .into_iter()
            .map(|(key, problem)| (key.to_owned(), problem))
            .collect();
        Arc::new(fake)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn announce(&self) {
        let subscribers = self.lock().subscribers.clone();
        for subscriber in subscribers {
            torchsnap_base::best_effort::discard(
                subscriber.unbounded_send(()),
                "the receiver may be gone",
            );
        }
    }

    /// The host registered the shortcuts again with `problems` as the
    /// outcome; announces it.
    pub fn replace(&self, problems: impl IntoIterator<Item = (&'static str, ShortcutProblem)>) {
        self.set_silently(problems);
        self.announce();
    }

    /// Like [`Self::replace`], without the announcement: what a lost one
    /// leaves behind.
    pub fn set_silently(
        &self,
        problems: impl IntoIterator<Item = (&'static str, ShortcutProblem)>,
    ) {
        self.lock().problems = problems
            .into_iter()
            .map(|(key, problem)| (key.to_owned(), problem))
            .collect();
    }

    /// Runs `hook` after the next `problems` call took its snapshot and
    /// before it returns: a change that lands between the model's first
    /// read and whatever it does next.
    pub fn after_next_read(&self, hook: impl FnOnce(&FakeShortcuts) + Send + 'static) {
        self.lock().after_next_read = Some(Box::new(hook));
    }

    /// Tells the subscribers a lag swallowed announcements.
    pub fn lag(&self) {
        self.announce();
    }

    /// How many times `problems` was called.
    pub fn reads(&self) -> usize {
        self.lock().reads
    }

    /// How many times the host was asked to register the shortcuts again.
    pub fn reregisters(&self) -> usize {
        self.lock().reregisters
    }

    /// The gadget and the shortcut of each trigger, in order.
    pub fn triggered(&self) -> Vec<(String, String)> {
        self.lock().triggered.clone()
    }

    /// How many subscribers still listen.
    pub fn listening(&self) -> usize {
        self.lock()
            .subscribers
            .iter()
            .filter(|subscriber| !subscriber.is_closed())
            .count()
    }
}

impl ShortcutsPort for FakeShortcuts {
    fn problems(&self) -> BTreeMap<String, ShortcutProblem> {
        let (snapshot, hook) = {
            let mut state = self.lock();
            state.reads += 1;
            (state.problems.clone(), state.after_next_read.take())
        };
        if let Some(hook) = hook {
            hook(self);
        }
        snapshot
    }

    fn changes(&self) -> BoxStream<'static, ()> {
        let (sender, receiver) = mpsc::unbounded();
        self.lock().subscribers.push(sender);
        receiver.boxed()
    }

    fn reregister(&self) {
        self.lock().reregisters += 1;
    }

    fn trigger(&self, gadget: String, shortcut: String) {
        self.lock().triggered.push((gadget, shortcut));
    }
}

/// A shortcuts model over `fake`, for tests of views that show problems.
pub fn shortcuts_model(fake: Arc<FakeShortcuts>, cx: &mut App) -> Entity<ShortcutsModel> {
    let port: Arc<dyn ShortcutsPort> = fake;
    cx.new(|cx| ShortcutsModel::new(port, cx))
}
