// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// DarkModeCap
//
// The computer's dark mode, which `dark-mode = true` in the
// manifest grants whole: reading it and setting it. A gadget
// may set it at any time, also without a recent user action.
//
// The host cannot end a change it started: the system may be
// waiting for the user's consent. The cap therefore stays
// marked as changing until the system answered, whether or not
// the gadget still waits for the answer.
// =========================================================

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::oneshot;

use crate::host_api::host::{HostError, HostServices};

/// An earlier change of the gadget still runs.
#[derive(Debug, thiserror::Error)]
#[error("a dark mode change is still running")]
pub struct DarkModeChanging;

pub struct DarkModeCap {
    services: Arc<dyn HostServices>,
    changing: Arc<AtomicBool>,
}

impl DarkModeCap {
    pub fn new(services: Arc<dyn HostServices>) -> Self {
        Self {
            services,
            changing: Arc::default(),
        }
    }

    /// Whether dark mode is on, `None` where there is none or it cannot be
    /// read.
    pub fn get(&self) -> Option<bool> {
        self.services.dark_mode()
    }

    /// Starts the change and answers on the returned channel once the system
    /// made it or reported a failure. Dropping the receiver leaves the change
    /// running and marked as such.
    pub fn start_set(
        &self,
        enabled: bool,
    ) -> Result<oneshot::Receiver<Result<(), HostError>>, DarkModeChanging> {
        if self.changing.swap(true, Ordering::SeqCst) {
            return Err(DarkModeChanging);
        }
        let answer = self.services.start_set_dark_mode(enabled);
        let changing = Arc::clone(&self.changing);
        let (deliver, delivered) = oneshot::channel();
        torchsnap_base::runtime::spawn(async move {
            let outcome = answer.await;
            changing.store(false, Ordering::SeqCst);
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

#[cfg(test)]
#[path = "dark_mode_tests.rs"]
mod tests;
