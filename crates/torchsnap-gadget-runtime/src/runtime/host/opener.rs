// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener host import
//
// Thin bridge layer converting between WIT types and the
// native `OpenerCap` capability, which checks the permissions.
// The check for a recent user action is here, as native gadgets and
// the links of a view use the capability without it.
// Each call blocks until the platform opener exits, at most until
// the call's deadline or the gadget's turn-off. The wait counts
// against the call's time like any other.
// =========================================================

use std::time::Instant;

use crate::bindings;
use torchsnap_gadget_services::caps::{OpenerCap, OpenerCapError};
use torchsnap_gadget_services::host_api::host::OpenLimit;

use super::super::GadgetState;

impl From<OpenerCapError> for bindings::torchsnap::host::opener::OpenerError {
    fn from(e: OpenerCapError) -> Self {
        match e {
            OpenerCapError::Denied(_) => Self::Denied(e.guest_message()),
            OpenerCapError::InvalidUrl { .. } => Self::InvalidUrl(e.guest_message()),
            OpenerCapError::RelativePath => Self::InvalidPath(e.guest_message()),
            OpenerCapError::BackendFailure(_) => Self::Other(e.guest_message()),
        }
    }
}

type GuestOpenerError = bindings::torchsnap::host::opener::OpenerError;

impl GadgetState {
    /// How long an opener call may wait for the system: until the deadline
    /// of the running call, or until the gadget is turned off.
    pub(super) fn open_limit(&self) -> OpenLimit {
        OpenLimit {
            deadline: self.budget.deadline(),
            cancel: self.budget.abort_flag(),
        }
    }

    /// Runs the opener call `open` for a recent user action and hands its
    /// outcome to the guest, or stops the call when a failed open was cut:
    /// by the gadget's turn-off or at the call's deadline. Those stops trap
    /// like a WASI wait that is cut. An open that succeeded stands even
    /// then; the epoch callback stops the guest at its next look.
    fn open(
        &self,
        operation: &'static str,
        open: impl FnOnce(&OpenerCap, &OpenLimit) -> Result<(), OpenerCapError>,
    ) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        let limit = self.open_limit();
        let opened = self
            .require_user_action()
            .map_err(OpenerCapError::Denied)
            .and_then(|()| open(self.caps().opener(), &limit));
        if opened.is_err() {
            if self.budget.aborted() {
                return Err(wasmtime::Trap::Interrupt.into());
            }
            if limit
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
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
        self.open("open_url", |opener, limit| opener.open_url(&url, limit))
    }

    fn open_path(&mut self, path: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        self.open("open_path", |opener, limit| opener.open_path(&path, limit))
    }

    fn reveal_path(&mut self, path: String) -> wasmtime::Result<Result<(), GuestOpenerError>> {
        self.open("reveal_path", |opener, limit| {
            opener.reveal_path(&path, limit)
        })
    }
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
