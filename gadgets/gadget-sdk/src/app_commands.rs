// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's own commands: quit, the settings, the update check and the
//! developer tools.
//!
//! The manifest names each command the gadget may run under
//! `[permissions] app-commands`. Each call also needs a user action in the
//! last 30 seconds.

use crate::torchsnap::host::app_commands as wit;

wit_error! {
    mirrors wit::AppCommandError;
    /// Why a command did not run.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum AppCommandError {
        /// The manifest does not grant the command, or the call did not
        /// follow a user action within 30 seconds. The text says which.
        Denied(why: String) => "not permitted: {why}",
        Other(why: String) => "{why}",
    }
}

/// Quit Torchsnap.
pub fn quit() -> Result<(), AppCommandError> {
    crate::imports::app_commands::quit().map_err(Into::into)
}

/// Open the settings window.
pub fn open_settings() -> Result<(), AppCommandError> {
    crate::imports::app_commands::open_settings().map_err(Into::into)
}

/// Look for a new version of Torchsnap.
pub fn check_for_updates() -> Result<(), AppCommandError> {
    crate::imports::app_commands::check_for_updates().map_err(Into::into)
}

/// Open the developer tools.
pub fn open_developer_tools() -> Result<(), AppCommandError> {
    crate::imports::app_commands::open_developer_tools().map_err(Into::into)
}

#[cfg(test)]
#[path = "app_commands_tests.rs"]
mod tests;
