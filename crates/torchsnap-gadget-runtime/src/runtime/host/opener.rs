// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener host import
//
// Thin bridge layer converting between WIT types and the
// native `OpenerCap` capability, which checks the permissions.
// Each call blocks until the platform opener exits, at most until
// the call's ceiling or the gadget's turn-off. The guest computes
// nothing meanwhile, so the wait is credited to the call's budget
// as time in the host.
// =========================================================

use std::time::Instant;

use crate::bindings;
use torchsnap_caps::OpenerCapError;
use torchsnap_host_api::host::OpenLimit;

use super::super::GadgetState;

impl From<OpenerCapError> for bindings::torchsnap::host::opener::OpenerError {
    fn from(e: OpenerCapError) -> Self {
        match e {
            OpenerCapError::PermissionDenied(_) => Self::PermissionDenied(e.guest_message()),
            OpenerCapError::InvalidUrl { .. } => Self::InvalidUrl(e.guest_message()),
            OpenerCapError::RelativePath => Self::InvalidPath(e.guest_message()),
            OpenerCapError::BackendFailure(_) => Self::Other(e.guest_message()),
        }
    }
}

type GuestOpenerError = bindings::torchsnap::host::opener::OpenerError;

impl GadgetState {
    /// How long an opener call may wait for the system: until the ceiling
    /// of the running call, or until the gadget is turned off.
    fn open_limit(&self) -> OpenLimit {
        OpenLimit {
            deadline: self.budget.ceiling_deadline(),
            cancel: self.budget.abort_flag(),
        }
    }

    /// Hands the outcome of an opener call to the guest, or stops the call
    /// when a failed open was cut: by the gadget's turn-off or at the call's
    /// ceiling. Those stops trap like a WASI wait that is cut. An open that
    /// succeeded stands even then; the epoch callback stops the guest at
    /// its next look.
    fn opened(
        &mut self,
        operation: &'static str,
        limit: &OpenLimit,
        opened: Result<(), OpenerCapError>,
    ) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        if opened.is_err() {
            if self.budget.aborted() {
                return Err(wasmtime::Trap::Interrupt.into());
            }
            if limit
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
                self.budget.mark_ceiling_reached();
                return Err(wasmtime::Trap::Interrupt.into());
            }
        }
        Ok(self
            .logged("gadget.cap.opener", operation, opened)
            .map_err(Into::into))
    }
}

impl bindings::torchsnap::host::opener::Host for GadgetState {
    fn open_url(&mut self, url: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().open_url(&url, &limit)
        };
        self.opened("open_url", &limit, opened)
    }

    fn open_path(&mut self, path: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().open_path(&path, &limit)
        };
        self.opened("open_path", &limit, opened)
    }

    fn reveal_path(&mut self, path: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = {
            let _wait = self.budget.host_wait();
            self.caps().opener().reveal_path(&path, &limit)
        };
        self.opened("reveal_path", &limit, opened)
    }
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
