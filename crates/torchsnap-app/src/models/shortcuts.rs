// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutsModel`: why global shortcuts do not work, per settings key,
//! over `ShortcutsPort`.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{Context, Task};
use torchsnap_core::shortcuts::ShortcutProblem;

use crate::bridge::pump;
use crate::ports::shortcuts::ShortcutsPort;

pub struct ShortcutsModel {
    port: Arc<dyn ShortcutsPort>,
    problems: BTreeMap<String, ShortcutProblem>,
    _pump: Task<()>,
}

impl ShortcutsModel {
    pub fn new(port: Arc<dyn ShortcutsPort>, cx: &mut Context<Self>) -> Self {
        // Subscribing first is what keeps a change that lands during the
        // first read: it waits on the stream and the model reads again.
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        Self {
            problems: port.problems(),
            port,
            _pump,
        }
    }

    /// The port the model reads, for code that asks the host to register
    /// the shortcuts again.
    pub fn port(&self) -> Arc<dyn ShortcutsPort> {
        Arc::clone(&self.port)
    }

    /// Why the shortcut stored under `settings_key` is not registered.
    /// `None` while it works.
    pub fn problem(&self, settings_key: &str) -> Option<&ShortcutProblem> {
        self.problems.get(settings_key)
    }

    fn apply(&mut self, (): (), cx: &mut Context<Self>) {
        let fresh = self.port.problems();
        if fresh != self.problems {
            self.problems = fresh;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{AppContext as _, Entity, Subscription, TestAppContext};

    use super::*;
    use crate::test_support::shortcuts::FakeShortcuts;

    fn taken(label: &str) -> ShortcutProblem {
        ShortcutProblem::TakenBy {
            label: label.to_owned(),
        }
    }

    struct Rig {
        model: Entity<ShortcutsModel>,
        notified: Rc<Cell<usize>>,
        _observer: Subscription,
    }

    fn rig(fake: &Arc<FakeShortcuts>, cx: &mut TestAppContext) -> Rig {
        let port: Arc<dyn ShortcutsPort> = fake.clone();
        let notified = Rc::new(Cell::new(0));
        let counter = notified.clone();
        cx.update(|cx| {
            let model = cx.new(|cx| ShortcutsModel::new(port, cx));
            let _observer = cx.observe(&model, move |_, _| counter.set(counter.get() + 1));
            Rig {
                model,
                notified,
                _observer,
            }
        })
    }

    impl Rig {
        fn problem(&self, key: &str, cx: &mut TestAppContext) -> Option<ShortcutProblem> {
            self.model
                .read_with(cx, |model, _| model.problem(key).cloned())
        }
    }

    #[gpui::test]
    fn the_first_read_shows_the_problems_of_the_latest_registration(cx: &mut TestAppContext) {
        let fake = FakeShortcuts::new([("globalShortcut", ShortcutProblem::Missing)]);
        let rig = rig(&fake, cx);
        assert_eq!(
            rig.problem("globalShortcut", cx),
            Some(ShortcutProblem::Missing)
        );
        assert_eq!(rig.problem("shortcut.open-clipboard", cx), None);
    }

    #[gpui::test]
    fn a_change_between_the_first_read_and_the_subscription_is_not_lost(cx: &mut TestAppContext) {
        let fake = FakeShortcuts::new([("globalShortcut", ShortcutProblem::Missing)]);
        // The host registers again right after the first read answered.
        fake.after_next_read(|fake| fake.replace([("globalShortcut", taken("Clipboard"))]));

        let rig = rig(&fake, cx);
        cx.run_until_parked();

        assert_eq!(
            rig.problem("globalShortcut", cx),
            Some(taken("Clipboard")),
            "the announcement made after the first read must still arrive"
        );
    }

    #[gpui::test]
    fn an_announcement_replaces_the_problems_and_notifies(cx: &mut TestAppContext) {
        let fake = FakeShortcuts::new([("globalShortcut", ShortcutProblem::Missing)]);
        let rig = rig(&fake, cx);

        fake.replace([("shortcut.open-clipboard", taken("Launcher"))]);
        cx.run_until_parked();

        assert_eq!(rig.problem("globalShortcut", cx), None);
        assert_eq!(
            rig.problem("shortcut.open-clipboard", cx),
            Some(taken("Launcher"))
        );
        assert_eq!(rig.notified.get(), 1);
    }

    #[gpui::test]
    fn an_announcement_without_a_difference_does_not_notify(cx: &mut TestAppContext) {
        let fake = FakeShortcuts::new([("globalShortcut", ShortcutProblem::Missing)]);
        let rig = rig(&fake, cx);
        fake.replace([("globalShortcut", ShortcutProblem::Missing)]);
        cx.run_until_parked();
        assert_eq!(rig.notified.get(), 0);
    }

    #[gpui::test]
    fn a_lag_reads_everything_again(cx: &mut TestAppContext) {
        let fake = FakeShortcuts::new([]);
        let rig = rig(&fake, cx);
        // The announcement of this change was swallowed by a lag.
        fake.set_silently([("globalShortcut", ShortcutProblem::Missing)]);
        assert_eq!(rig.problem("globalShortcut", cx), None);

        fake.lag();
        cx.run_until_parked();

        assert_eq!(
            rig.problem("globalShortcut", cx),
            Some(ShortcutProblem::Missing)
        );
    }

    #[gpui::test]
    fn dropping_the_model_ends_the_subscription(cx: &mut TestAppContext) {
        let fake = FakeShortcuts::new([]);
        let rig = rig(&fake, cx);
        assert_eq!(fake.listening(), 1);
        drop(rig);
        cx.run_until_parked();
        fake.replace([]);
        cx.run_until_parked();
        assert_eq!(fake.listening(), 0);
    }
}
