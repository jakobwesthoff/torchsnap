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
//!
//! One model serves the process: [`provide`] sets it, [`model`] and
//! [`try_model`] read it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Context, Entity, EventEmitter, Global, Task};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_install::{
    InstallOrigin, InstallRequestId, InstallRequestView, PendingGadget, QueueArrival,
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
    pending: HashMap<GadgetId, PendingGadget>,
    arrival: QueueArrival,
    /// Why the last uninstall failed, until dismissed.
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
    pub fn pending(&self) -> &HashMap<GadgetId, PendingGadget> {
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
    pub fn uninstall(&mut self, id: &GadgetId, cx: &mut Context<Self>) {
        self.run(id, "Could not uninstall the gadget", cx, |port, id| {
            port.uninstall(id)
        });
    }

    /// The id of the gadget whose archive `path` is, when it is one a
    /// failed load can be uninstalled by. See
    /// [`InstallPort::unloaded_gadget_id`].
    pub fn unloaded_gadget_id(&self, path: &Path) -> Option<GadgetId> {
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
            let failure = "Could not uninstall the gadget";
            let error = match job.await {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(error) => Some(PortError::caused_by(failure, error)),
            };
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.unloading.remove(&path);
                if let Some(error) = error {
                    log::warn!(reason:% = error; "{failure}: {error}");
                    this.error = Some(error);
                }
                cx.notify();
            }));
        })
        .detach();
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
    pub fn confirm(&mut self, id: &InstallRequestId, cx: &mut Context<Self>) {
        let (port, id) = (self.port.clone(), id.clone());
        let job = self.pool.run(cx, move || port.confirm(&id));
        cx.spawn(async move |_, _| match job.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log::warn!(reason:% = error; "Could not install the gadget: the install was refused: {error}"),
            Err(error) => log::warn!(reason:% = error; "Could not run the install: {error}"),
        })
        .detach();
    }

    /// Drops the request `id` without installing it.
    pub fn dismiss(&mut self, id: &InstallRequestId, cx: &mut Context<Self>) {
        let (port, id) = (self.port.clone(), id.clone());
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
        let job = self
            .pool
            .run_port(cx, "Torchsnap did not restart", move || {
                port.restart_to_apply()
            });
        cx.spawn(async move |this, cx| {
            let outcome = job.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| match outcome {
                Ok(()) => cx.emit(RestartStarted),
                Err(error) => {
                    log::warn!(reason:% = error; "Could not restart: {error}");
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
        id: &GadgetId,
        failure: &'static str,
        cx: &mut Context<Self>,
        call: impl FnOnce(&dyn InstallPort, &GadgetId) -> Result<(), PortError> + Send + 'static,
    ) {
        let port = self.port.clone();
        let gadget = id.clone();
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
        let job = self.pool.run_port(cx, failure, call);
        cx.spawn(async move |this, cx| {
            let Err(error) = job.await else { return };
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                log::warn!(reason:% = error; "{failure}: {error}");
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

// =========================================================
// The process-wide model
// =========================================================

struct Install(Entity<InstallModel>);

impl Global for Install {}

/// Makes `model` the process-wide install model. Tests pass one over a
/// fake port.
pub fn provide(model: Entity<InstallModel>, cx: &mut App) {
    cx.set_global(Install(model));
}

/// The install model. Panics before the `feature_models` step, when no window
/// that shows installs can exist yet.
pub fn model(cx: &App) -> Entity<InstallModel> {
    cx.global::<Install>().0.clone()
}

/// The install model once it exists. A window test that does not care
/// about installs builds none.
pub fn try_model(cx: &App) -> Option<Entity<InstallModel>> {
    cx.try_global::<Install>().map(|install| install.0.clone())
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
