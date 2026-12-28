// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SystemActionsCap
//
// The actions of the computer, such as locking the screen or
// restarting. The manifest grants each action by name.
//
// The host cannot end an action it started: the system may be
// waiting for the user's consent. The cap therefore keeps each
// action marked as running until the system answered, so a
// gadget has at most one of each in flight, whether or not it
// still waits for the answer.
// =========================================================

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use torchsnap_gadget_manifest::permissions::SystemAction;

use crate::host_api::host::{HostError, HostServices};

/// Why an action did not start.
#[derive(Debug, thiserror::Error)]
pub enum SystemActionsCapError {
    #[error("permission denied: {0}")]
    Denied(String),
    #[error("this computer does not offer {}", .0.name())]
    Unavailable(SystemAction),
    #[error("{} is still running", .0.name())]
    Running(SystemAction),
}

impl SystemActionsCapError {
    /// The text of the WIT variant's payload.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied(message) => message.clone(),
            other => other.to_string(),
        }
    }
}

/// What a started action delivers.
pub type SystemActionOutcome = Result<(), HostError>;

pub struct SystemActionsCap {
    services: Arc<dyn HostServices>,
    granted: BTreeSet<SystemAction>,
    running: Arc<Mutex<BTreeSet<SystemAction>>>,
}

impl SystemActionsCap {
    pub fn new(services: Arc<dyn HostServices>, granted: BTreeSet<SystemAction>) -> Self {
        Self {
            services,
            granted,
            running: Arc::default(),
        }
    }

    /// The actions this computer offers, granted or not.
    pub fn available(&self) -> Vec<SystemAction> {
        self.services.system_actions()
    }

    /// Starts `action` and answers on the returned channel once the system
    /// took it on or reported a failure. The channel's sender lives in a
    /// task of the cap, so dropping the receiver leaves the action running
    /// and marked as such.
    pub fn start(
        &self,
        action: SystemAction,
    ) -> Result<oneshot::Receiver<SystemActionOutcome>, SystemActionsCapError> {
        if !self.granted.contains(&action) {
            return Err(SystemActionsCapError::Denied(format!(
                "{} not granted",
                action.name()
            )));
        }
        if !self.available().contains(&action) {
            return Err(SystemActionsCapError::Unavailable(action));
        }
        if !lock(&self.running).insert(action) {
            return Err(SystemActionsCapError::Running(action));
        }
        let answer = self.services.start_system_action(action);
        let running = Arc::clone(&self.running);
        let (deliver, delivered) = oneshot::channel();
        torchsnap_base::runtime::spawn(async move {
            let outcome = answer.await;
            lock(&running).remove(&action);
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
}

/// A panic never happens while the lock is held.
fn lock(
    running: &Mutex<BTreeSet<SystemAction>>,
) -> std::sync::MutexGuard<'_, BTreeSet<SystemAction>> {
    running.lock().expect("never poisoned")
}

#[cfg(test)]
#[path = "system_actions_tests.rs"]
mod tests;
