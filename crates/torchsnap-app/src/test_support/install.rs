// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeInstall`: a scripted `InstallPort` that records its calls.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::stream::BoxStream;
use gpui::{App, AppContext as _, Entity};
use torchsnap_install::InstallPaths;
use torchsnap_install::pending::PendingKind;
use torchsnap_install::queue::RequestStateView;
use torchsnap_install::{InstallOrigin, InstallRequestId, InstallRequestView, PendingGadget};

use crate::bridge::call::BlockingPool;
use crate::models::install::InstallModel;
use crate::ports::PortError;
use crate::ports::install::{InstallChange, InstallPort};
use crate::test_support::ids::gid;
use torchsnap_gadget_runtime::manifest::GadgetId;

/// The app data directory the fake's gadgets directory lies in.
pub const APP_DATA_DIR: &str = "/data";

/// The install paths of the fake. Its gadgets have no compiled code, so
/// the cache directory is only a placeholder.
fn fake_paths() -> InstallPaths {
    InstallPaths::new(Path::new(APP_DATA_DIR), Path::new("/cache"))
}

/// The archive `<APP_DATA_DIR>/gadgets/<id>.torchsnap`, where a gadget
/// that failed to load lies.
pub fn unloaded_archive(id: &str) -> PathBuf {
    fake_paths().archive(&gid(id))
}

#[derive(Default)]
struct State {
    queue: Vec<InstallRequestView>,
    pending: HashMap<GadgetId, PendingGadget>,
    /// What the next call of an operation (`uninstall`, `confirm`,
    /// `dismiss`, `restart`) answers
    /// with, once.
    failures: BTreeMap<&'static str, PortError>,
    calls: Vec<String>,
    subscribers: Vec<mpsc::UnboundedSender<InstallChange>>,
}

#[derive(Default)]
pub struct FakeInstall {
    state: Mutex<State>,
}

/// A request in the queue, still staging.
pub fn request(id: &str) -> InstallRequestView {
    InstallRequestView {
        id: InstallRequestId::new(id),
        origin: InstallOrigin::SettingsPicker,
        source_path: format!("/downloads/{id}.torchsnap"),
        state: RequestStateView::Staging,
    }
}

/// A pending change of `kind` to a gadget called Weather.
pub fn pending_gadget(kind: PendingKind) -> PendingGadget {
    let (version, previous_version) = match kind {
        PendingKind::Installed => (Some("1.0.0"), None),
        PendingKind::Replaced => (Some("2.0.0"), Some("1.0.0")),
        PendingKind::Uninstalled => (None, Some("1.0.0")),
        PendingKind::Reinstalled => (Some("1.0.0"), Some("1.0.0")),
    };
    PendingGadget {
        kind,
        name: "Weather".to_owned(),
        description: "Forecasts".to_owned(),
        version: version.map(str::to_owned),
        previous_version: previous_version.map(str::to_owned),
    }
}

impl FakeInstall {
    pub fn new(
        queue: Vec<InstallRequestView>,
        pending: impl IntoIterator<Item = (&'static str, PendingGadget)>,
    ) -> Arc<Self> {
        let fake = Self::default();
        {
            let mut state = fake.lock();
            state.queue = queue;
            state.pending = pending
                .into_iter()
                .map(|(id, gadget)| (gid(id), gadget))
                .collect();
        }
        Arc::new(fake)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn announce(&self, change: InstallChange) {
        let subscribers = self.lock().subscribers.clone();
        for subscriber in subscribers {
            torchsnap_base::best_effort::discard(
                subscriber.unbounded_send(change.clone()),
                "the receiver may be gone",
            );
        }
    }

    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    /// Replaces the queue and announces it, as core's `watch` does.
    pub fn set_queue(&self, queue: Vec<InstallRequestView>) {
        self.lock().queue = queue.clone();
        self.announce(InstallChange::Queue(queue));
    }

    /// Replaces the pending changes and announces them.
    pub fn set_pending(&self, pending: impl IntoIterator<Item = (&'static str, PendingGadget)>) {
        let pending: HashMap<GadgetId, PendingGadget> = pending
            .into_iter()
            .map(|(id, gadget)| (gid(id), gadget))
            .collect();
        self.lock().pending = pending.clone();
        self.announce(InstallChange::Pending(pending));
    }

    /// Makes the next `operation` (`"uninstall"`, `"uninstall-unloaded"`,
    /// `"confirm"`, `"dismiss"` or `"restart"`) fail.
    pub fn script_failure(&self, operation: &'static str, error: PortError) {
        self.lock().failures.insert(operation, error);
    }

    /// How many subscribers still listen.
    pub fn listening(&self) -> usize {
        self.lock()
            .subscribers
            .iter()
            .filter(|subscriber| !subscriber.is_closed())
            .count()
    }

    fn operation(&self, name: &'static str, id: &str) -> Result<(), PortError> {
        let mut state = self.lock();
        state.calls.push(format!("{name} {id}"));
        state.failures.remove(name).map_or(Ok(()), Err)
    }
}

/// An install model over `fake`, its file work on GPUI's test executor,
/// for tests of views that read it.
pub fn install_model(fake: Arc<FakeInstall>, cx: &mut App) -> Entity<InstallModel> {
    let port: Arc<dyn InstallPort> = fake;
    cx.new(|cx| InstallModel::with_pool(port, BlockingPool::TEST_EXECUTOR, cx))
}

impl InstallPort for FakeInstall {
    fn queue(&self) -> Vec<InstallRequestView> {
        self.lock().queue.clone()
    }

    fn pending(&self) -> HashMap<GadgetId, PendingGadget> {
        self.lock().pending.clone()
    }

    fn changes(&self) -> BoxStream<'static, InstallChange> {
        let (sender, receiver) = mpsc::unbounded();
        let mut state = self.lock();
        // Core's watch channels start with their current value.
        torchsnap_base::best_effort::discard(
            sender.unbounded_send(InstallChange::Queue(state.queue.clone())),
            "the receiver may be gone",
        );
        torchsnap_base::best_effort::discard(
            sender.unbounded_send(InstallChange::Pending(state.pending.clone())),
            "the receiver may be gone",
        );
        state.subscribers.push(sender);
        receiver.boxed()
    }

    fn uninstall(&self, id: &GadgetId) -> Result<(), PortError> {
        self.operation("uninstall", id.as_str())
    }

    fn unloaded_gadget_id(&self, path: &Path) -> Option<GadgetId> {
        fake_paths().unloaded_archive_id(path)
    }

    /// Succeeds like core: the gadget is then pending as uninstalled, named
    /// by its id.
    fn uninstall_unloaded(&self, path: &Path) -> Result<(), PortError> {
        self.operation("uninstall-unloaded", &path.display().to_string())?;
        if let Some(id) = self.unloaded_gadget_id(path) {
            let pending = {
                let mut state = self.lock();
                state.pending.insert(
                    id.clone(),
                    PendingGadget {
                        kind: PendingKind::Uninstalled,
                        name: id.to_string(),
                        description: String::new(),
                        version: None,
                        previous_version: None,
                    },
                );
                state.pending.clone()
            };
            self.announce(InstallChange::Pending(pending));
        }
        Ok(())
    }

    fn submit(&self, paths: &[PathBuf], origin: InstallOrigin) {
        let shown: Vec<String> = paths
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        self.lock()
            .calls
            .push(format!("submit {origin:?} {}", shown.join(" ")));
    }

    fn confirm(&self, id: &InstallRequestId) -> Result<(), PortError> {
        self.operation("confirm", id.as_str())
    }

    fn dismiss(&self, id: &InstallRequestId) -> Result<(), PortError> {
        self.operation("dismiss", id.as_str())
    }

    fn restart_to_apply(&self) -> Result<(), PortError> {
        self.operation("restart", "")
    }
}
