// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `UpdatePort` over core's update state machine and the feed backend.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use torchsnap_base::error::Chain;

use futures::stream::BoxStream;
use futures::{Stream, StreamExt as _};
use semver::Version;
use tokio::sync::broadcast;
use torchsnap_base::settings::store::SettingsStore;
use torchsnap_platform::Platform;
use torchsnap_updates::backend::{
    CheckContext, CheckError, CheckOutcome, InstallError, Offer, Progress, UpdateBackend,
};
use torchsnap_updates::engine::{FeedBackend, SetupError};
use torchsnap_updates::state::{
    InstallOutcome, Phase, Trigger, UpdateConfig, UpdateEvent, UpdateMachine,
};
use torchsnap_updates::target::UpdateTarget;

use super::bundle_swap::PlatformBundleSwap;
use crate::bridge::pump::{self, Broadcast};
use crate::ports::update::UpdatePort;

/// Events the machine sends while no model listens. A model that falls
/// further behind than this reads the phase again.
const EVENT_CAPACITY: usize = 64;

pub struct CoreUpdate {
    machine: Arc<UpdateMachine>,
    events: broadcast::Sender<UpdateEvent>,
}

/// What [`CoreUpdate::new`] needs besides the backend.
pub struct UpdateParts {
    pub settings: Arc<dyn SettingsStore>,
    /// Where the "show launcher after the update" marker goes.
    pub data_dir: PathBuf,
    pub context: CheckContext,
    /// Gadget installs and uninstalls the restart will also apply.
    pub pending_gadget_changes: Box<dyn Fn() -> usize + Send + Sync>,
}

impl CoreUpdate {
    pub fn new(backend: Arc<dyn UpdateBackend>, parts: UpdateParts) -> Self {
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let sender = events.clone();
        let mut config = UpdateConfig::new(backend, parts.settings, parts.data_dir, parts.context);
        config.pending_gadget_changes = parts.pending_gadget_changes;
        // A send fails only while nobody listens, which loses nothing: a
        // model reads the phase when it subscribes.
        config.events = Box::new(move |event| {
            torchsnap_base::best_effort::discard(sender.send(event), "the receiver may be gone");
        });
        Self {
            machine: Arc::new(UpdateMachine::new(config)),
            events,
        }
    }
}

// =========================================================
// The production backend
// =========================================================

/// The feed backend over the platform's bundle installer. Fails when the
/// feed override names a URL the build does not accept.
pub fn feed_backend(platform: &Platform) -> Result<Arc<dyn UpdateBackend>, SetupError> {
    let swap = Arc::new(PlatformBundleSwap::new(platform.bundle.clone()));
    Ok(Arc::new(FeedBackend::from_environment(swap)?))
}

/// What a check tells the feed about this copy.
pub fn check_context(platform: &Platform) -> CheckContext {
    let installed = Version::parse(env!("CARGO_PKG_VERSION"))
        .expect("Cargo only builds packages with a semver version");
    // The macOS version only matters to the feed's `min_macos`, which the
    // feed ignores for any other system. There it is not read, so no check
    // logs a warning about it.
    let os_version = match UpdateTarget::current() {
        UpdateTarget::Mac { .. } => platform.system.os_version().unwrap_or_else(|error| {
            // A Mac whose version cannot be read must not be told that no
            // release fits it, so it counts as newer than any `min_macos`.
            log::warn!(
                reason:% = Chain(&error); "Could not read the macOS version, so updates are not held back: {}",
                Chain(&error)
            );
            (u32::MAX, 0, 0)
        }),
        UpdateTarget::Linux { .. } => (0, 0, 0),
    };
    CheckContext {
        installed,
        os_version,
    }
}

/// Stands in for the feed backend when its setup failed, so the update
/// window still opens and says what is wrong instead of the app lacking
/// an update model.
pub struct UnavailableBackend {
    error: SetupError,
}

impl UnavailableBackend {
    pub fn new(error: SetupError) -> Self {
        Self { error }
    }
}

impl UpdateBackend for UnavailableBackend {
    fn check(&self, _context: &CheckContext) -> Result<CheckOutcome, CheckError> {
        Err(CheckError::InvalidFeed(Box::new(self.error.clone())))
    }

    fn install(&self, _offer: &Offer, _progress: &dyn Fn(Progress)) -> Result<(), InstallError> {
        Err(InstallError::Staging(Box::new(self.error.clone())))
    }

    fn relaunch(&self) -> Result<(), InstallError> {
        Err(InstallError::Relaunch(Box::new(self.error.clone())))
    }
}

/// A receiver that fell behind lost events, so what it gets instead is
/// the phase the machine is in now.
fn lag_to_phase(
    items: impl Stream<Item = Broadcast<UpdateEvent>> + Send + 'static,
    machine: Arc<UpdateMachine>,
) -> impl Stream<Item = UpdateEvent> + Send + 'static {
    items.map(move |item| match item {
        Broadcast::Item(event) => event,
        Broadcast::Lagged(_) => UpdateEvent::PhaseChanged(machine.phase()),
    })
}

impl UpdatePort for CoreUpdate {
    fn phase(&self) -> Phase {
        self.machine.phase()
    }

    fn changes(&self) -> BoxStream<'static, UpdateEvent> {
        lag_to_phase(
            pump::broadcast_stream(self.events.subscribe()),
            self.machine.clone(),
        )
        .boxed()
    }

    fn check(&self, trigger: Trigger) {
        self.machine.run_check(trigger);
    }

    fn install(&self, version: Option<&str>) -> InstallOutcome {
        self.machine.install(version)
    }

    fn skip(&self, version: &str) {
        self.machine.skip(version);
    }

    fn window_closed(&self) {
        self.machine.window_closed();
    }

    fn check_if_due(&self, interval: Duration) {
        self.machine.check_if_due(interval);
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
