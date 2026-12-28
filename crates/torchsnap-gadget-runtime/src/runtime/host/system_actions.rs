// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System actions host import
//
// Thin bridge layer converting between WIT types and the
// native `SystemActionsCap` capability, which checks the grant
// of each action and whether the computer offers it. The check
// for a recent user action is here, as for the opener.
//
// A start is a request (ADR 44): the action may wait for the
// user's consent for longer than a guest call may run.
// =========================================================

use torchsnap_gadget_manifest::permissions::SystemAction;
use torchsnap_gadget_services::caps::SystemActionsCapError;

use crate::bindings::torchsnap::host::requests::{RequestId, StartError};
use crate::bindings::torchsnap::host::system_actions::{
    Host, SystemAction as GuestAction, SystemActionError,
};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work, request_thread};

const TARGET: &str = "gadget.cap.system-actions";

impl From<GuestAction> for SystemAction {
    fn from(action: GuestAction) -> Self {
        match action {
            GuestAction::LockScreen => Self::LockScreen,
            GuestAction::Sleep => Self::Sleep,
            GuestAction::Restart => Self::Restart,
            GuestAction::ShutDown => Self::ShutDown,
            GuestAction::LogOut => Self::LogOut,
            GuestAction::ToggleDarkMode => Self::ToggleDarkMode,
            GuestAction::EmptyTrash => Self::EmptyTrash,
            GuestAction::StartScreenSaver => Self::StartScreenSaver,
            GuestAction::EjectDisc => Self::EjectDisc,
        }
    }
}

impl From<SystemAction> for GuestAction {
    fn from(action: SystemAction) -> Self {
        match action {
            SystemAction::LockScreen => Self::LockScreen,
            SystemAction::Sleep => Self::Sleep,
            SystemAction::Restart => Self::Restart,
            SystemAction::ShutDown => Self::ShutDown,
            SystemAction::LogOut => Self::LogOut,
            SystemAction::ToggleDarkMode => Self::ToggleDarkMode,
            SystemAction::EmptyTrash => Self::EmptyTrash,
            SystemAction::StartScreenSaver => Self::StartScreenSaver,
            SystemAction::EjectDisc => Self::EjectDisc,
        }
    }
}

/// How a refusal at `start` reaches the gadget.
fn start_error(error: &SystemActionsCapError) -> StartError {
    let message = error.guest_message();
    match error {
        SystemActionsCapError::Denied(_) => StartError::Denied(message),
        SystemActionsCapError::Running(_) => StartError::Busy(message),
        SystemActionsCapError::Unavailable(_) => StartError::Other(message),
    }
}

impl Host for GadgetState {
    fn available(&mut self) -> Vec<GuestAction> {
        self.caps()
            .system_actions()
            .available()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    fn start(&mut self, action: GuestAction) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let action = SystemAction::from(action);
        let started = self
            .require_user_action()
            .map_err(SystemActionsCapError::Denied)
            .and_then(|()| self.caps().system_actions().start(action));
        let delivered = self
            .logged(TARGET, "start", started)
            .map_err(|error| start_error(&error))?;
        let console = self.console.with_op(self.current_op);
        let work = Work::with_id(
            Kind::SystemAction,
            move |request| async move {
                let outcome = match delivered.await {
                    Ok(outcome) => outcome.map_err(|error| error.reported()),
                    Err(_) => Err("the system did not answer".to_owned()),
                };
                if let Err(why) = &outcome {
                    console.with_thread(request_thread(request)).write(
                        torchsnap_base::console::Level::Warn,
                        TARGET,
                        format!("{} failed: {why}", action.name()),
                        Vec::new(),
                        None,
                    );
                }
                Outcome::SystemAction(outcome.map_err(SystemActionError::Failed))
            },
            // The action cannot be ended; dropping the wait frees the
            // table's slot, and the cap keeps the action marked as running.
            Stop::Drop,
        );
        self.start_request(&table, work, owner)
    }

    fn take(&mut self, request: RequestId) -> Option<Result<(), SystemActionError>> {
        match self.table_for_take()?.take(request, Kind::SystemAction)? {
            Outcome::SystemAction(result) => Some(result),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "system_actions_tests.rs"]
mod tests;
