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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, EventEmitter, Task};
use torchsnap_core::gadget_install::{
    InstallOrigin, InstallRequestView, PendingGadget, QueueArrival,
};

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

/// "Restart now" left its marker and started the helper that opens the
/// app again once this process has exited. The app quits for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestartStarted;

/// What a drop or a pick that holds a file of another kind says.
const ARCHIVES_ONLY: &str = "Only .torchsnap files can be installed as gadgets.";

fn is_archive(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("torchsnap"))
}

pub struct InstallModel {
    port: Arc<dyn InstallPort>,
    requests: Vec<InstallRequestView>,
    pending: HashMap<String, PendingGadget>,
    arrival: QueueArrival,
    /// Why the last uninstall or undo failed, until dismissed.
    error: Option<PortError>,
    /// The archives of failed loads whose uninstall runs.
    unloading: HashSet<PathBuf>,
    restarting: bool,
    pool: BlockingPool,
    _pump: Task<()>,
}

impl EventEmitter<InstallRequestArrived> for InstallModel {}
impl EventEmitter<RestartStarted> for InstallModel {}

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
            unloading: HashSet::new(),
            restarting: false,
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

    /// The port the model works through, for callers that cannot reach
    /// the model from the thread they run on.
    pub fn port(&self) -> Arc<dyn InstallPort> {
        Arc::clone(&self.port)
    }

    /// The request the review shows: the first of the queue, since one
    /// review is open at a time.
    pub fn under_review(&self) -> Option<&InstallRequestView> {
        self.requests.first()
    }

    /// Whether "Restart now" is on its way.
    pub fn is_restarting(&self) -> bool {
        self.restarting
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

    /// The id of the gadget whose archive `path` is, when it is one a
    /// failed load can be uninstalled by. See
    /// [`InstallPort::unloaded_gadget_id`].
    pub fn unloaded_gadget_id(&self, path: &Path) -> Option<String> {
        self.port.unloaded_gadget_id(path)
    }

    /// Whether the uninstall of the failed load at `path` runs. The page
    /// hides the button meanwhile, and a second call is ignored.
    pub fn is_uninstalling_unloaded(&self, path: &Path) -> bool {
        self.unloading.contains(path)
    }

    /// Removes the gadget whose archive at `path` failed to load, at the
    /// next start. The change shows up in `pending` once core has
    /// recorded it. A call while the same path is being uninstalled does
    /// nothing: the second one would only be refused for the change the
    /// first records.
    pub fn uninstall_unloaded(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.unloading.insert(path.to_owned()) {
            return;
        }
        cx.notify();
        let (port, call_path) = (self.port.clone(), path.to_owned());
        let job = self
            .pool
            .run(cx, move || port.uninstall_unloaded(&call_path));
        let path = path.to_owned();
        cx.spawn(async move |this, cx| {
            let failure = "Failed to uninstall the gadget";
            let error = match job.await {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(error) => Some(PortError::caused_by(failure, error)),
            };
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.unloading.remove(&path);
                if let Some(error) = error {
                    log::warn!("{failure}: {error}");
                    this.error = Some(error);
                }
                cx.notify();
            }));
        })
        .detach();
    }

    /// Takes back a change made since start, before it applies.
    pub fn undo(&mut self, id: &str, cx: &mut Context<Self>) {
        self.run(id, "Failed to undo the change", cx, |port, id| {
            port.undo(id)
        });
    }

    /// Queues archives the user picked or dropped in the settings
    /// window. A file of another kind among them rejects the whole
    /// batch with a banner: a half-accepted drop would hide which file
    /// was left out.
    pub fn submit_picked(
        &mut self,
        paths: Vec<PathBuf>,
        origin: InstallOrigin,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        if !paths.iter().all(|path| is_archive(path)) {
            self.error = Some(PortError::new(ARCHIVES_ONLY));
            cx.notify();
            return;
        }
        self.submit_opened(paths, origin, cx);
    }

    /// Queues what the system or a second launch handed over. Core
    /// ignores what is no archive and logs it: the person opened a file
    /// in Finder and has no window to show a banner in.
    pub fn submit_opened(
        &mut self,
        paths: Vec<PathBuf>,
        origin: InstallOrigin,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let port = self.port.clone();
        self.spawn_job("The archive was not queued", cx, move || {
            port.submit(&paths, origin);
            Ok(())
        });
    }

    /// Installs the ready request `id`. A refusal ends as a failed
    /// request in the queue, which the review shows with its reason.
    pub fn confirm(&mut self, id: &str, cx: &mut Context<Self>) {
        let (port, id) = (self.port.clone(), id.to_owned());
        let job = self.pool.run(cx, move || port.confirm(&id));
        cx.spawn(async move |_, _| match job.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log::warn!("the install was refused: {error}"),
            Err(error) => log::warn!("the install did not run: {error}"),
        })
        .detach();
    }

    /// Drops the request `id` without installing it.
    pub fn dismiss(&mut self, id: &str, cx: &mut Context<Self>) {
        let (port, id) = (self.port.clone(), id.to_owned());
        self.spawn_job("The request was not dismissed", cx, move || {
            port.dismiss(&id)
        });
    }

    /// Restarts the app to apply the pending gadget changes. The app
    /// quits through [`RestartStarted`] once the port started the
    /// restart.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if self.restarting {
            return;
        }
        self.restarting = true;
        cx.notify();
        let port = self.port.clone();
        let job = self.pool.run(cx, move || port.restart_to_apply());
        cx.spawn(async move |this, cx| {
            let outcome = match job.await {
                Ok(outcome) => outcome,
                Err(error) => Err(PortError::caused_by("Torchsnap did not restart", error)),
            };
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| match outcome {
                Ok(()) => cx.emit(RestartStarted),
                Err(error) => {
                    log::warn!("the restart failed: {error}");
                    this.restarting = false;
                    this.error = Some(error);
                    cx.notify();
                }
            }));
        })
        .detach();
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
        self.spawn_job(failure, cx, move || call(port.as_ref(), &gadget));
    }

    /// Runs `call` on the blocking pool and shows its failure as the
    /// model's error.
    fn spawn_job(
        &mut self,
        failure: &'static str,
        cx: &mut Context<Self>,
        call: impl FnOnce() -> Result<(), PortError> + Send + 'static,
    ) {
        let job = self.pool.run(cx, call);
        cx.spawn(async move |this, cx| {
            let error = match job.await {
                Ok(Ok(())) => return,
                Ok(Err(error)) => error,
                Err(error) => PortError::caused_by(failure, error),
            };
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                log::warn!("{failure}: {error}");
                this.error = Some(error);
                cx.notify();
            }));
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
    use std::path::PathBuf;
    use std::rc::Rc;

    use gpui::{AppContext as _, Entity, Subscription, TestAppContext};
    use torchsnap_core::error::SharedError;
    use torchsnap_core::gadget_install::InstallOrigin;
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
        rig_on(fake, BlockingPool::TestExecutor, cx)
    }

    fn rig_on(fake: Arc<FakeInstall>, pool: BlockingPool, cx: &mut TestAppContext) -> Rig {
        let port: Arc<dyn InstallPort> = fake.clone();
        let notified = Rc::new(Cell::new(0));
        let arrivals = Rc::new(Cell::new(0));
        let (counter, arrival_counter) = (notified.clone(), arrivals.clone());
        let model = cx.update(|cx| cx.new(|cx| InstallModel::with_pool(port, pool, cx)));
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
            PortError::caused_by("Could not remove", SharedError::msg("busy")),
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
    fn an_uninstall_of_a_failed_load_goes_to_the_port_by_its_path(cx: &mut TestAppContext) {
        use crate::test_support::install::unloaded_archive;
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        let path = unloaded_archive("weather");

        rig.model
            .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
        cx.run_until_parked();

        assert_eq!(
            rig.fake.calls(),
            ["uninstall-unloaded /data/gadgets/weather.torchsnap"]
        );
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn a_second_uninstall_of_a_failed_load_while_the_first_runs_makes_no_second_call(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::install::unloaded_archive;
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        let path = unloaded_archive("weather");

        let during = rig.model.update(cx, |model, cx| {
            model.uninstall_unloaded(&path, cx);
            model.uninstall_unloaded(&path, cx);
            model.is_uninstalling_unloaded(&path)
        });
        cx.run_until_parked();

        assert!(during, "the job is shown as running");
        assert_eq!(
            rig.fake.calls(),
            ["uninstall-unloaded /data/gadgets/weather.torchsnap"]
        );
        assert!(
            !rig.model
                .read_with(cx, |model, _| model.is_uninstalling_unloaded(&path))
        );
    }

    #[gpui::test]
    fn a_failed_uninstall_of_a_failed_load_can_be_tried_again(cx: &mut TestAppContext) {
        use crate::test_support::install::unloaded_archive;
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        let path = unloaded_archive("weather");
        rig.fake
            .script_failure("uninstall-unloaded", PortError::new("Busy"));
        rig.model
            .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
        cx.run_until_parked();
        assert!(
            !rig.model
                .read_with(cx, |model, _| model.is_uninstalling_unloaded(&path))
        );

        rig.model
            .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
        cx.run_until_parked();

        assert_eq!(rig.fake.calls().len(), 2);
    }

    #[gpui::test]
    fn a_refused_uninstall_of_a_failed_load_shows_its_reason(cx: &mut TestAppContext) {
        use crate::test_support::install::unloaded_archive;
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.fake.script_failure(
            "uninstall-unloaded",
            PortError::new("The gadget was not uninstalled"),
        );

        rig.model.update(cx, |model, cx| {
            model.uninstall_unloaded(&unloaded_archive("weather"), cx)
        });
        cx.run_until_parked();

        let message = rig
            .model
            .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
        assert_eq!(message.as_deref(), Some("The gadget was not uninstalled"));
    }

    #[gpui::test]
    fn the_model_names_the_id_of_an_archive_in_the_gadgets_directory(cx: &mut TestAppContext) {
        use crate::test_support::install::unloaded_archive;
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);

        let (inside, outside) = rig.model.read_with(cx, |model, _| {
            (
                model.unloaded_gadget_id(&unloaded_archive("weather")),
                model.unloaded_gadget_id(Path::new("/elsewhere/weather.torchsnap")),
            )
        });

        assert_eq!(inside.as_deref(), Some("weather"));
        assert_eq!(outside, None);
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
    fn a_job_the_pool_lost_shows_its_sentence_and_the_background_task_text(
        cx: &mut TestAppContext,
    ) {
        let rig = rig_on(FakeInstall::new(Vec::new(), []), BlockingPool::Failing, cx);

        rig.model
            .update(cx, |model, cx| model.uninstall("weather", cx));
        cx.run_until_parked();

        let shown = rig
            .model
            .read_with(cx, |model, _| model.error().map(ToString::to_string));
        assert_eq!(
            shown.as_deref(),
            Some("Failed to uninstall the gadget: a background task failed")
        );
        assert!(rig.fake.calls().is_empty(), "the lost job never ran");
    }

    #[gpui::test]
    fn an_uninstall_of_a_failed_load_the_pool_lost_shows_its_sentence_and_can_be_tried_again(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::install::unloaded_archive;
        let rig = rig_on(FakeInstall::new(Vec::new(), []), BlockingPool::Failing, cx);
        let path = unloaded_archive("weather");

        rig.model
            .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
        cx.run_until_parked();

        let (shown, running) = rig.model.read_with(cx, |model, _| {
            (
                model.error().map(ToString::to_string),
                model.is_uninstalling_unloaded(&path),
            )
        });
        assert_eq!(
            shown.as_deref(),
            Some("Failed to uninstall the gadget: a background task failed")
        );
        assert!(!running, "the button comes back");
        assert!(rig.fake.calls().is_empty(), "the lost job never ran");
    }

    #[gpui::test]
    fn a_restart_the_pool_lost_shows_its_sentence_and_the_background_task_text(
        cx: &mut TestAppContext,
    ) {
        let rig = rig_on(FakeInstall::new(Vec::new(), []), BlockingPool::Failing, cx);

        rig.model.update(cx, |model, cx| model.restart(cx));
        cx.run_until_parked();

        let (shown, restarting) = rig.model.read_with(cx, |model, _| {
            (
                model.error().map(ToString::to_string),
                model.is_restarting(),
            )
        });
        assert_eq!(
            shown.as_deref(),
            Some("Torchsnap did not restart: a background task failed")
        );
        assert!(!restarting);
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

    fn calls_with_prefix(rig: &Rig, prefix: &str) -> Vec<String> {
        rig.fake
            .calls()
            .into_iter()
            .filter(|call| call.starts_with(prefix))
            .collect()
    }

    #[gpui::test]
    fn picked_archives_go_to_the_port_with_their_origin(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model.update(cx, |model, cx| {
            model.submit_picked(
                vec![
                    PathBuf::from("/d/a.torchsnap"),
                    PathBuf::from("/d/b.TORCHSNAP"),
                ],
                InstallOrigin::SettingsDrop,
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(
            calls_with_prefix(&rig, "submit"),
            ["submit SettingsDrop /d/a.torchsnap /d/b.TORCHSNAP"]
        );
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn a_drop_with_a_file_that_is_no_archive_is_rejected_whole(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model.update(cx, |model, cx| {
            model.submit_picked(
                vec![
                    PathBuf::from("/d/a.torchsnap"),
                    PathBuf::from("/d/notes.txt"),
                ],
                InstallOrigin::SettingsDrop,
                cx,
            );
        });
        cx.run_until_parked();
        assert!(
            calls_with_prefix(&rig, "submit").is_empty(),
            "nothing queued"
        );
        let message = rig
            .model
            .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
        assert_eq!(
            message.as_deref(),
            Some("Only .torchsnap files can be installed as gadgets.")
        );
    }

    #[gpui::test]
    fn an_empty_drop_does_nothing(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model.update(cx, |model, cx| {
            model.submit_picked(Vec::new(), InstallOrigin::SettingsDrop, cx)
        });
        cx.run_until_parked();
        assert!(rig.fake.calls().is_empty());
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn opened_files_are_queued_and_other_paths_are_left_to_the_port(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model.update(cx, |model, cx| {
            model.submit_opened(
                vec![
                    PathBuf::from("/d/a.torchsnap"),
                    PathBuf::from("/d/notes.txt"),
                ],
                InstallOrigin::OsOpenFile,
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(
            calls_with_prefix(&rig, "submit"),
            ["submit OsOpenFile /d/a.torchsnap /d/notes.txt"]
        );
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn confirming_and_dismissing_go_to_the_port(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
        rig.model.update(cx, |model, cx| model.confirm("r1", cx));
        rig.model.update(cx, |model, cx| model.dismiss("r2", cx));
        cx.run_until_parked();
        // The calls run side by side on the pool, so their order is open.
        let mut calls = rig.fake.calls();
        calls.sort();
        assert_eq!(calls, ["confirm r1", "dismiss r2"]);
    }

    #[gpui::test]
    fn a_refused_confirm_leaves_no_banner_because_the_request_shows_it(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
        rig.fake
            .script_failure("confirm", PortError::new("The gadget was not installed"));
        rig.model.update(cx, |model, cx| model.confirm("r1", cx));
        cx.run_until_parked();
        assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
    }

    #[gpui::test]
    fn a_restart_asks_the_port_and_then_announces_that_the_app_should_quit(
        cx: &mut TestAppContext,
    ) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        let quits = Rc::new(Cell::new(0));
        let counter = quits.clone();
        let _quit = cx.update(|cx| {
            cx.subscribe(&rig.model, move |_, _: &RestartStarted, _| {
                counter.set(counter.get() + 1);
            })
        });
        rig.model.update(cx, |model, cx| model.restart(cx));
        assert!(rig.model.read_with(cx, |model, _| model.is_restarting()));
        cx.run_until_parked();
        assert_eq!(rig.fake.calls(), ["restart "]);
        assert_eq!(quits.get(), 1);
    }

    #[gpui::test]
    fn a_failed_restart_shows_its_reason_and_allows_another_try(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.fake.script_failure(
            "restart",
            PortError::caused_by(
                "Torchsnap did not restart",
                SharedError::msg("not in an app bundle"),
            ),
        );
        rig.model.update(cx, |model, cx| model.restart(cx));
        cx.run_until_parked();
        let (message, restarting) = rig.model.read_with(cx, |model, _| {
            (
                model.error().map(|e| e.message.clone()),
                model.is_restarting(),
            )
        });
        assert_eq!(message.as_deref(), Some("Torchsnap did not restart"));
        assert!(!restarting);
    }

    #[gpui::test]
    fn a_second_restart_press_while_one_runs_is_ignored(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(Vec::new(), []), cx);
        rig.model.update(cx, |model, cx| {
            model.restart(cx);
            model.restart(cx);
        });
        cx.run_until_parked();
        assert_eq!(calls_with_prefix(&rig, "restart"), ["restart "]);
    }

    #[gpui::test]
    fn the_request_under_review_is_the_first_of_the_queue(cx: &mut TestAppContext) {
        let rig = rig(FakeInstall::new(vec![request("r1"), request("r2")], []), cx);
        let first = rig
            .model
            .read_with(cx, |model, _| model.under_review().map(|r| r.id.clone()));
        assert_eq!(first.as_deref(), Some("r1"));
        rig.fake.set_queue(vec![request("r2")]);
        cx.run_until_parked();
        let first = rig
            .model
            .read_with(cx, |model, _| model.under_review().map(|r| r.id.clone()));
        assert_eq!(first.as_deref(), Some("r2"));
    }
}
