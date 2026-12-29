// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Launchables host import
//
// Thin bridge layer converting between WIT types and the
// native `LaunchablesCap` capability, which checks the grant
// of each kind. The check of `open` for a recent user action
// is here, as for the opener.
//
// A list is a request (ADR 44): a scan of the system can take
// longer than a guest call may run. It follows no user action
// and lends no stamp. An open blocks like a call of the
// opener.
// =========================================================

use std::time::Instant;

use torchsnap_gadget_manifest::permissions::LaunchableKind;
use torchsnap_gadget_services::caps::LaunchablesCapError;
use torchsnap_gadget_services::host_api::host::{HostLaunchable, OpenLimit};

use crate::bindings::torchsnap::host::launchables::{
    Host, Launchable, LaunchableIcon, LaunchableKind as GuestKind, LaunchablesError,
};
use crate::bindings::torchsnap::host::requests::{RequestId, StartError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work, request_thread};

const TARGET: &str = "gadget.cap.launchables";

impl From<GuestKind> for LaunchableKind {
    fn from(kind: GuestKind) -> Self {
        match kind {
            GuestKind::Application => Self::Application,
            GuestKind::SettingsPane => Self::SettingsPane,
        }
    }
}

impl From<HostLaunchable> for Launchable {
    fn from(launchable: HostLaunchable) -> Self {
        Self {
            id: launchable.id,
            name: launchable.name,
            keywords: launchable.keywords,
            path: launchable.path,
            icon: LaunchableIcon {
                reference: launchable.icon,
            },
        }
    }
}

impl From<&LaunchablesCapError> for LaunchablesError {
    fn from(error: &LaunchablesCapError) -> Self {
        let message = error.guest_message();
        match error {
            LaunchablesCapError::Denied(_) => Self::Denied(message),
            LaunchablesCapError::Listing(_) | LaunchablesCapError::Host(_) => Self::Other(message),
        }
    }
}

/// How a refusal at `start-list` reaches the gadget.
fn start_error(error: &LaunchablesCapError) -> StartError {
    let message = error.guest_message();
    match error {
        LaunchablesCapError::Denied(_) => StartError::Denied(message),
        LaunchablesCapError::Listing(_) => StartError::Busy(message),
        LaunchablesCapError::Host(_) => StartError::Other(message),
    }
}

impl Host for GadgetState {
    fn start_list(&mut self, kind: GuestKind) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let kind = LaunchableKind::from(kind);
        // A row shows a glyph until its picture is drawn, so each drawn one
        // has the catalogs matched again.
        let published = self.published.clone();
        let icon_drawn = Box::new(move || {
            if let Some(catalog) = &published {
                catalog.changed();
            }
        });
        let started = self.caps().launchables().start_list(kind, icon_drawn);
        let delivered = self
            .logged(TARGET, "start-list", started)
            .map_err(|error| start_error(&error))?;
        let console = self.console.with_op(self.current_op);
        let work = Work::with_id(
            Kind::Launchables,
            move |request| async move {
                let outcome = match delivered.await {
                    Ok(outcome) => outcome.map_err(|error| error.reported()),
                    Err(_) => Err("the system did not answer".to_owned()),
                };
                if let Err(why) = &outcome {
                    console.with_thread(request_thread(request)).write(
                        torchsnap_base::console::Level::Warn,
                        TARGET,
                        format!("listing the {} kind failed: {why}", kind.name()),
                        Vec::new(),
                        None,
                    );
                }
                Outcome::Launchables(
                    outcome
                        .map(|found| found.into_iter().map(Into::into).collect())
                        .map_err(LaunchablesError::Other),
                )
            },
            // The scan cannot be ended; dropping the wait frees the table's
            // slot, and the cap keeps the kind marked as listing.
            Stop::Drop,
        );
        self.start_request(&table, work, owner)
    }

    fn take_list(
        &mut self,
        request: RequestId,
    ) -> Option<Result<Vec<Launchable>, LaunchablesError>> {
        match self.table_for_take()?.take(request, Kind::Launchables)? {
            Outcome::Launchables(result) => Some(result),
            _ => None,
        }
    }

    fn open(
        &mut self,
        kind: GuestKind,
        id: String,
    ) -> wasmtime::Result<Result<(), LaunchablesError>> {
        let limit = OpenLimit {
            deadline: self.budget.deadline(),
            cancel: self.budget.abort_flag(),
        };
        let opened = self
            .require_user_action()
            .map_err(LaunchablesCapError::Denied)
            .and_then(|()| self.caps().launchables().open(kind.into(), &id, &limit));
        // An open cut by the gadget's turn-off or the call's deadline traps,
        // as a call of the opener does.
        if opened.is_err()
            && (self.budget.aborted()
                || limit
                    .deadline
                    .is_some_and(|deadline| Instant::now() >= deadline))
        {
            return Err(wasmtime::Trap::Interrupt.into());
        }
        Ok(self
            .logged(TARGET, "open", opened)
            .map_err(|error| LaunchablesError::from(&error)))
    }
}

#[cfg(test)]
#[path = "launchables_tests.rs"]
mod tests;
