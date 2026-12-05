// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
    let fake = FakeShortcuts::new([("global_shortcut", ShortcutProblem::Missing)]);
    let rig = rig(&fake, cx);
    assert_eq!(
        rig.problem("global_shortcut", cx),
        Some(ShortcutProblem::Missing)
    );
    assert_eq!(rig.problem("shortcut.open-clipboard", cx), None);
}

#[gpui::test]
fn a_change_between_the_first_read_and_the_subscription_is_not_lost(cx: &mut TestAppContext) {
    let fake = FakeShortcuts::new([("global_shortcut", ShortcutProblem::Missing)]);
    // The host registers again right after the first read answered.
    fake.after_next_read(|fake| fake.replace([("global_shortcut", taken("Clipboard"))]));

    let rig = rig(&fake, cx);
    cx.run_until_parked();

    assert_eq!(
        rig.problem("global_shortcut", cx),
        Some(taken("Clipboard")),
        "the announcement made after the first read must still arrive"
    );
}

#[gpui::test]
fn an_announcement_replaces_the_problems_and_notifies(cx: &mut TestAppContext) {
    let fake = FakeShortcuts::new([("global_shortcut", ShortcutProblem::Missing)]);
    let rig = rig(&fake, cx);

    fake.replace([("shortcut.open-clipboard", taken("Launcher"))]);
    cx.run_until_parked();

    assert_eq!(rig.problem("global_shortcut", cx), None);
    assert_eq!(
        rig.problem("shortcut.open-clipboard", cx),
        Some(taken("Launcher"))
    );
    assert_eq!(rig.notified.get(), 1);
}

#[gpui::test]
fn an_announcement_without_a_difference_does_not_notify(cx: &mut TestAppContext) {
    let fake = FakeShortcuts::new([("global_shortcut", ShortcutProblem::Missing)]);
    let rig = rig(&fake, cx);
    fake.replace([("global_shortcut", ShortcutProblem::Missing)]);
    cx.run_until_parked();
    assert_eq!(rig.notified.get(), 0);
}

#[gpui::test]
fn a_lag_reads_everything_again(cx: &mut TestAppContext) {
    let fake = FakeShortcuts::new([]);
    let rig = rig(&fake, cx);
    // The announcement of this change was swallowed by a lag.
    fake.set_silently([("global_shortcut", ShortcutProblem::Missing)]);
    assert_eq!(rig.problem("global_shortcut", cx), None);

    fake.lag();
    cx.run_until_parked();

    assert_eq!(
        rig.problem("global_shortcut", cx),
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
