// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// App commands host import
//
// Thin bridge layer converting between WIT types and the
// native `AppCommandsCap` capability, which checks the grant
// of each command. The check for a recent user action is
// here, as for the opener.
//
// A command only hands its work to the app and returns, so a
// quit is under way while the guest call that asked for it
// still runs.
// =========================================================

use crate::bindings;
use torchsnap_gadget_services::caps::{AppCommandsCap, AppCommandsCapError};

use super::super::GadgetState;

type GuestAppCommandError = bindings::torchsnap::host::app_commands::AppCommandError;

impl From<AppCommandsCapError> for GuestAppCommandError {
    fn from(e: AppCommandsCapError) -> Self {
        match e {
            AppCommandsCapError::Denied(_) => Self::Denied(e.guest_message()),
        }
    }
}

impl GadgetState {
    /// Runs the command `run` for a recent user action.
    fn app_command(
        &mut self,
        operation: &'static str,
        run: impl FnOnce(&AppCommandsCap) -> Result<(), AppCommandsCapError>,
    ) -> Result<(), GuestAppCommandError> {
        let ran = self
            .require_user_action()
            .map_err(AppCommandsCapError::Denied)
            .and_then(|()| run(self.caps().app_commands()));
        self.logged("gadget.cap.app-commands", operation, ran)
            .map_err(Into::into)
    }
}

impl bindings::torchsnap::host::app_commands::Host for GadgetState {
    fn quit(&mut self) -> Result<(), GuestAppCommandError> {
        self.app_command("quit", AppCommandsCap::quit)
    }

    fn open_settings(&mut self) -> Result<(), GuestAppCommandError> {
        self.app_command("open_settings", AppCommandsCap::open_settings)
    }

    fn check_for_updates(&mut self) -> Result<(), GuestAppCommandError> {
        self.app_command("check_for_updates", AppCommandsCap::check_for_updates)
    }

    fn open_developer_tools(&mut self) -> Result<(), GuestAppCommandError> {
        self.app_command("open_developer_tools", AppCommandsCap::open_developer_tools)
    }
}

#[cfg(test)]
#[path = "app_commands_tests.rs"]
mod tests;
