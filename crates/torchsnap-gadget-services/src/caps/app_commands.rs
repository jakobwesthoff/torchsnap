// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// AppCommandsCap
//
// The app's own commands, one method per command. The manifest
// grants each command by name, and every method checks its
// own grant.
// =========================================================

use std::collections::BTreeSet;
use std::sync::Arc;

use torchsnap_gadget_manifest::permissions::AppCommand;

use crate::host_api::host::HostServices;

/// Why a command did not run.
#[derive(Debug, thiserror::Error)]
pub enum AppCommandsCapError {
    #[error("permission denied: {0}")]
    Denied(String),
}

impl AppCommandsCapError {
    /// The text of the WIT variant's payload.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied(message) => message.clone(),
        }
    }
}

pub struct AppCommandsCap {
    services: Arc<dyn HostServices>,
    granted: BTreeSet<AppCommand>,
}

impl AppCommandsCap {
    pub fn new(services: Arc<dyn HostServices>, granted: BTreeSet<AppCommand>) -> Self {
        Self { services, granted }
    }

    pub fn quit(&self) -> Result<(), AppCommandsCapError> {
        self.check(AppCommand::Quit)?;
        self.services.quit();
        Ok(())
    }

    pub fn open_settings(&self) -> Result<(), AppCommandsCapError> {
        self.check(AppCommand::OpenSettings)?;
        self.services.show_settings(None);
        Ok(())
    }

    pub fn check_for_updates(&self) -> Result<(), AppCommandsCapError> {
        self.check(AppCommand::CheckForUpdates)?;
        self.services.check_for_updates();
        Ok(())
    }

    pub fn open_developer_tools(&self) -> Result<(), AppCommandsCapError> {
        self.check(AppCommand::OpenDeveloperTools)?;
        self.services.show_devtools();
        Ok(())
    }

    fn check(&self, command: AppCommand) -> Result<(), AppCommandsCapError> {
        if self.granted.contains(&command) {
            Ok(())
        } else {
            Err(AppCommandsCapError::Denied(format!(
                "{} not granted",
                command.name()
            )))
        }
    }
}

#[cfg(test)]
#[path = "app_commands_tests.rs"]
mod tests;
