// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Dark mode host import
//
// Thin bridge layer converting between WIT types and the
// native `DarkModeCap` capability. The grant is the whole
// check: unlike an action of `system-actions`, a change needs
// no recent user action (ADR 103), so a gadget can switch by
// the time of day.
//
// A set is a request (ADR 44): the system may wait for the
// user's consent for longer than a guest call may run.
// =========================================================

use crate::bindings::torchsnap::host::dark_mode::{DarkModeError, Host};
use crate::bindings::torchsnap::host::requests::{RequestId, StartError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work, request_thread};

const TARGET: &str = "gadget.cap.dark-mode";

impl Host for GadgetState {
    fn get(&mut self) -> Option<bool> {
        self.caps().dark_mode().get()
    }

    fn start_set(&mut self, enabled: bool) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let started = self.caps().dark_mode().start_set(enabled);
        let delivered = self
            .logged(TARGET, "start-set", started)
            .map_err(|error| StartError::Busy(error.to_string()))?;
        let console = self.console.with_op(self.current_op);
        let work = Work::with_id(
            Kind::DarkMode,
            move |request| async move {
                let outcome = match delivered.await {
                    Ok(outcome) => outcome.map_err(|error| error.reported()),
                    Err(_) => Err("the system did not answer".to_owned()),
                };
                if let Err(why) = &outcome {
                    console.with_thread(request_thread(request)).write(
                        torchsnap_base::console::Level::Warn,
                        TARGET,
                        format!("set failed: {why}"),
                        Vec::new(),
                        None,
                    );
                }
                Outcome::DarkMode(outcome.map_err(DarkModeError::Failed))
            },
            // The change cannot be ended; dropping the wait frees the
            // table's slot, and the cap stays marked as changing.
            Stop::Drop,
        );
        self.start_request(&table, work, owner)
    }

    fn take_set(&mut self, request: RequestId) -> Option<Result<(), DarkModeError>> {
        match self.table_for_take()?.take(request, Kind::DarkMode)? {
            Outcome::DarkMode(result) => Some(result),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "dark_mode_tests.rs"]
mod tests;
