// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InstallModel`: the install queue and the gadget changes that wait for
//! a restart, over `InstallPort`.
//!
//! The queue holds the archives a user picked, dropped or opened, one
//! review each. The pending changes are what an install, update or
//! uninstall leaves for the next start: the Gadgets page shows them per
//! gadget and counts them for the restart prompt.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Context, EventEmitter, Task};
use torchsnap_core::gadget_install::{InstallRequestView, PendingGadget, QueueArrival};

use crate::bridge::call::BlockingPool;
use crate::bridge::pump;
use crate::ports::PortError;
use crate::ports::install::{InstallChange, InstallPort};

/// The queue went from empty to non-empty, or the model started with
/// requests waiting. The settings window shows the Gadgets page for it,
/// and only for it: a queue that stays non-empty does not pull a user
/// back from another page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallRequestArrived;

pub struct InstallModel {
    port: Arc<dyn InstallPort>,
    requests: Vec<InstallRequestView>,
    pending: HashMap<String, PendingGadget>,
    arrival: QueueArrival,
    /// Why the last uninstall or undo failed, until dismissed.
    error: Option<PortError>,
    pool: BlockingPool,
    _pump: Task<()>,
}

impl EventEmitter<InstallRequestArrived> for InstallModel {}

impl InstallModel {
    pub fn new(port: Arc<dyn InstallPort>, cx: &mut Context<Self>) -> Self {
        Self::with_pool(port, BlockingPool::Core, cx)
    }

    /// A model whose file work runs on `pool`; tests pass the test
    /// executor.
    pub fn with_pool(
        port: Arc<dyn InstallPort>,
        pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        // Subscribing first keeps a change that lands during the reads
        // below: it waits on the stream. The stream also starts with the
        // current values, which is how a queue that is non-empty at the
        // start reaches the arrival rule.
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        Self {
            requests: port.queue(),
            pending: port.pending(),
            port,
            arrival: QueueArrival::new(),
            error: None,
            pool,
            _pump,
        }
    }

    /// Every request, in arrival order. The first is the one under
    /// review.
    pub fn requests(&self) -> &[InstallRequestView] {
        &self.requests
    }

    /// The changes that apply after a restart, keyed by gadget id.
    pub fn pending(&self) -> &HashMap<String, PendingGadget> {
        &self.pending
    }

    pub fn error(&self) -> Option<&PortError> {
        self.error.as_ref()
    }

    pub fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        if self.error.take().is_some() {
            cx.notify();
        }
    }

    /// Removes a user gadget at the next start. The change shows up in
    /// `pending` once core has recorded it.
    pub fn uninstall(&mut self, id: &str, cx: &mut Context<Self>) {
        self.run(id, "Failed to uninstall the gadget", cx, |port, id| {
            port.uninstall(id)
        });
    }

    /// Takes back a change made since start, before it applies.
    pub fn undo(&mut self, id: &str, cx: &mut Context<Self>) {
        self.run(id, "Failed to undo the change", cx, |port, id| {
            port.undo(id)
        });
    }

    fn run(
        &mut self,
        id: &str,
        failure: &'static str,
        cx: &mut Context<Self>,
        call: impl FnOnce(&dyn InstallPort, &str) -> Result<(), PortError> + Send + 'static,
    ) {
        let port = self.port.clone();
        let gadget = id.to_owned();
        let job = self.pool.run(cx, move || call(port.as_ref(), &gadget));
        cx.spawn(async move |this, cx| {
            let error = match job.await {
                Ok(Ok(())) => return,
                Ok(Err(error)) => error,
                Err(error) => PortError::new(failure).with_detail(error.to_string()),
            };
            this.update(cx, |this, cx| {
                log::warn!("{failure}: {error}");
                this.error = Some(error);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply(&mut self, change: InstallChange, cx: &mut Context<Self>) {
        match change {
            InstallChange::Queue(requests) => {
                let arrived = self.arrival.observe(&requests);
                if requests != self.requests {
                    self.requests = requests;
                    cx.notify();
                }
                if arrived {
                    cx.emit(InstallRequestArrived);
                }
            }
            InstallChange::Pending(pending) => {
                if pending != self.pending {
                    self.pending = pending;
                    cx.notify();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{AppContext as _, Entity, Subscription, TestAppContext};
    use torchsnap_core::gadget_install::pending::PendingKind;

    use super::*;
    use crate::test_support::install::{FakeInstall, pending_gadget, request};

    struct Rig {
        fake: Arc<FakeInstall>,
        model: Entity<InstallModel>,
        notified: Rc<Cell<usize>>,
        arrivals: Rc<Cell<usize>>,
        _subscriptions: Vec<Subscription>,
    }

    fn rig(fake: Arc<FakeInstall>, cx: &mut TestAppContext) -> Rig {
        let port: Arc<dyn InstallPort> = fake.clone();
        let notified = Rc::new(Cell::new(0));
        let arrivals = Rc::new(Cell::new(0));
        let (counter, arrival_counter) = (notified.clone(), arrivals.clone());
        let model = cx.update(|cx| {
            cx.new(|cx| InstallModel::with_pool(port, BlockingPool::TestExecutor, cx))
        });
        let _subscriptions = cx.update(|cx| {
            vec![
                cx.observe(&model, move |_, _| counter.set(counter.get() + 1)),
                cx.subscribe(&model, move |_, _: &InstallRequestArrived, _| {
                    arrival_counter.set(arrival_counter.get() + 1);
                }),
            ]
        });
        cx.run_until_parked();
        Rig {
            fake,
            model,
            notified,
            arrivals,
            _subscriptions,
        }
    }

    fn ids(rig: &Rig, cx: &mut TestAppContext) -> Vec<String> {
        rig.model.read_with(cx, |model, _| {
            model.requests().iter().map(|r| r.id.clone()).collect()
        })
    }

    #[gpui::test]
    fn the_queue_and_the_pending_changes_come_from_the_port(cx: &mut TestAppContext) {
        let fake = FakeInstall::new(
            vec![request("r1")],
            [("weather", pending_gadget(PendingKind::Installed))],
        );
        let rig = rig(fake, cx);
        assert_eq!(ids(&rig, cx), ["r1"]);
        let count = rig.model.read_with(cx, |model, _| model.pending().len());
        assert_eq!(count, 1);
    }

    #[gpui::test]
    fn a_change_of_the_queue_shows_and_notifies(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        let before = rig.notified.get();
        rig.fake.set_queue(vec![request("r1"), request("r2")]);
        cx.run_until_parked();
        assert_eq!(ids(&rig, cx), ["r1", "r2"]);
        assert_eq!(rig.notified.get(), before + 1);
    }

    #[gpui::test]
    fn a_change_of_the_pending_changes_shows_and_notifies(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        let before = rig.notified.get();
        rig.fake
            .set_pending([("weather", pending_gadget(PendingKind::Uninstalled))]);
        cx.run_until_parked();
        let kind = rig.model.read_with(cx, |model, _| {
            model.pending().get("weather").map(|gadget| gadget.kind)
        });
        assert_eq!(kind, Some(PendingKind::Uninstalled));
        assert_eq!(rig.notified.get(), before + 1);
    }

    #[gpui::test]
    fn an_unchanged_snapshot_does_not_notify(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
        let before = rig.notified.get();
        rig.fake.set_queue(vec![request("r1")]);
        cx.run_until_parked();
        assert_eq!(rig.notified.get(), before);
    }

    #[gpui::test]
    fn a_request_arriving_in_an_empty_queue_is_announced_once(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        assert_eq!(rig.arrivals.get(), 0);

        rig.fake.set_queue(vec![request("r1")]);
        cx.run_until_parked();
        assert_eq!(rig.arrivals.get(), 1);

        // Still waiting: the user may have gone to another page on
        // purpose.
        rig.fake.set_queue(vec![request("r1"), request("r2")]);
        cx.run_until_parked();
        assert_eq!(rig.arrivals.get(), 1);

        rig.fake.set_queue(Vec::new());
        cx.run_until_parked();
        rig.fake.set_queue(vec![request("r3")]);
        cx.run_until_parked();
        assert_eq!(rig.arrivals.get(), 2);
    }

    #[gpui::test]
    fn requests_waiting_at_the_start_count_as_an_arrival(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
        assert_eq!(rig.arrivals.get(), 1);
    }

    #[gpui::test]
    fn an_uninstall_goes_to_the_port_and_leaves_no_error(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model
            .update(cx, |model, cx| model.uninstall("weather", cx));
        cx.run_until_parked();
        assert_eq!(rig.fake.calls(), ["uninstall weather"]);
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn a_failed_uninstall_keeps_its_reason_until_dismissed(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.fake.script_failure(
            "uninstall",
            PortError::new("Could not remove").with_detail("busy"),
        );
        rig.model
            .update(cx, |model, cx| model.uninstall("weather", cx));
        cx.run_until_parked();
        let message = rig
            .model
            .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
        assert_eq!(message.as_deref(), Some("Could not remove"));

        rig.model.update(cx, |model, cx| model.dismiss_error(cx));
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn an_undo_goes_to_the_port_and_a_failure_shows(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model.update(cx, |model, cx| model.undo("weather", cx));
        cx.run_until_parked();
        assert_eq!(rig.fake.calls(), ["undo weather"]);

        rig.fake
            .script_failure("undo", PortError::new("Nothing to undo"));
        rig.model.update(cx, |model, cx| model.undo("weather", cx));
        cx.run_until_parked();
        let message = rig
            .model
            .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
        assert_eq!(message.as_deref(), Some("Nothing to undo"));
    }

    #[gpui::test]
    fn dropping_the_model_ends_the_subscription(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        assert!(rig.fake.listening() >= 1);
        let Rig {
            fake,
            model,
            _subscriptions,
            ..
        } = rig;
        drop(_subscriptions);
        drop(model);
        cx.run_until_parked();
        // The pump task ends with its model; the next announcement finds
        // the receiver gone.
        fake.set_queue(vec![request("r1")]);
        cx.run_until_parked();
        assert_eq!(fake.listening(), 0);
    }
}
