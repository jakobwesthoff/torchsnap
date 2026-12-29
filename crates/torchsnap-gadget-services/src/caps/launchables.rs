// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// LaunchablesCap
//
// The applications and the pages of the system settings: list
// them, open one, draw the icon of one. The manifest grants
// each kind by name, and every list and open is checked
// against the grant of its kind.
//
// A scan cannot be ended. The cap therefore keeps a kind
// marked as listing until the host answered, so a gadget has
// at most one list of each kind in flight, whether or not it
// still waits for the answer.
// =========================================================

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use torchsnap_gadget_manifest::permissions::LaunchableKind;

use crate::host_api::entry_icon::EntryIcon;
use crate::host_api::host::{HostError, HostLaunchable, HostServices, OpenLimit};

/// Why a list did not start or an open failed.
#[derive(Debug, thiserror::Error)]
pub enum LaunchablesCapError {
    #[error("permission denied: {0}")]
    Denied(String),
    #[error("a list of the {} kind is still running", .0.name())]
    Listing(LaunchableKind),
    /// What the host reported for a failed open.
    #[error(transparent)]
    Host(#[from] HostError),
}

impl LaunchablesCapError {
    /// The text of the WIT variant's payload.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied(message) => message.clone(),
            Self::Host(error) => error.reported(),
            Self::Listing(_) => self.to_string(),
        }
    }
}

/// What a started list delivers.
pub type ListOutcome = Result<Vec<HostLaunchable>, HostError>;

pub struct LaunchablesCap {
    services: Arc<dyn HostServices>,
    granted: BTreeSet<LaunchableKind>,
    listing: Arc<Mutex<BTreeSet<LaunchableKind>>>,
}

impl LaunchablesCap {
    pub fn new(services: Arc<dyn HostServices>, granted: BTreeSet<LaunchableKind>) -> Self {
        Self {
            services,
            granted,
            listing: Arc::default(),
        }
    }

    /// Starts to list `kind` and answers on the returned channel. The host
    /// calls `icon_drawn` for each icon it draws after the answer. The
    /// channel's sender lives in a task of the cap, so dropping the receiver
    /// leaves the scan running and marked as such.
    pub fn start_list(
        &self,
        kind: LaunchableKind,
        icon_drawn: Box<dyn Fn() + Send>,
    ) -> Result<oneshot::Receiver<ListOutcome>, LaunchablesCapError> {
        self.require(kind)?;
        if !lock(&self.listing).insert(kind) {
            return Err(LaunchablesCapError::Listing(kind));
        }
        let answer = self.services.start_list_launchables(kind, icon_drawn);
        let listing = Arc::clone(&self.listing);
        let (deliver, delivered) = oneshot::channel();
        torchsnap_base::runtime::spawn(async move {
            let outcome = answer.await;
            lock(&listing).remove(&kind);
            // A host that dropped the sender leaves the receiver to say so.
            if let Ok(outcome) = outcome {
                torchsnap_base::best_effort::discard(
                    deliver.send(outcome),
                    "the gadget may have stopped waiting",
                );
            }
        });
        Ok(delivered)
    }

    /// Opens the launchable `id` of `kind`, which the host knows from its
    /// last list.
    pub fn open(
        &self,
        kind: LaunchableKind,
        id: &str,
        limit: &OpenLimit,
    ) -> Result<(), LaunchablesCapError> {
        self.require(kind)?;
        Ok(self.services.open_launchable(kind, id, limit)?)
    }

    /// The icon behind `reference`, `None` for one the host never handed
    /// out. A reference names no kind, so the grant of any kind draws it.
    pub fn icon(&self, reference: &str) -> Option<EntryIcon> {
        if self.granted.is_empty() {
            return None;
        }
        self.services.launchable_icon(reference)
    }

    fn require(&self, kind: LaunchableKind) -> Result<(), LaunchablesCapError> {
        if self.granted.contains(&kind) {
            Ok(())
        } else {
            Err(LaunchablesCapError::Denied(format!(
                "{} not granted",
                kind.name()
            )))
        }
    }
}

/// A panic never happens while the lock is held.
fn lock(
    listing: &Mutex<BTreeSet<LaunchableKind>>,
) -> std::sync::MutexGuard<'_, BTreeSet<LaunchableKind>> {
    listing.lock().expect("never poisoned")
}

#[cfg(test)]
#[path = "launchables_tests.rs"]
mod tests;
