// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Actions of the computer itself: lock the screen, sleep, restart, empty
//! the trash and the others.
//!
//! The manifest names each action the gadget may start under
//! `[permissions] system-actions`, and [`available`] says which of them this
//! computer offers. [`run`] starts one inside a task and waits until the
//! system took it on, which can take as long as the system waits for the
//! user's consent:
//!
//! ```ignore
//! Cmd::task("lock-screen", async {
//!     Msg::Locked(system_actions::run(SystemAction::LockScreen).await.err().map(|e| e.to_string()))
//! })
//! ```

use serde::{Deserialize, Serialize};

use crate::executor::{RequestError, awaited, settled};
use crate::imports::system_actions as imports;
use crate::torchsnap::host::system_actions as wit;

/// One action of the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SystemAction {
    LockScreen,
    Sleep,
    Restart,
    ShutDown,
    LogOut,
    ToggleDarkMode,
    EmptyTrash,
    StartScreenSaver,
    EjectDisc,
}

impl SystemAction {
    /// The name the manifest writes under `[permissions] system-actions`.
    pub fn name(self) -> &'static str {
        match self {
            Self::LockScreen => "lock-screen",
            Self::Sleep => "sleep",
            Self::Restart => "restart",
            Self::ShutDown => "shut-down",
            Self::LogOut => "log-out",
            Self::ToggleDarkMode => "toggle-dark-mode",
            Self::EmptyTrash => "empty-trash",
            Self::StartScreenSaver => "start-screen-saver",
            Self::EjectDisc => "eject-disc",
        }
    }
}

impl From<wit::SystemAction> for SystemAction {
    fn from(action: wit::SystemAction) -> Self {
        match action {
            wit::SystemAction::LockScreen => Self::LockScreen,
            wit::SystemAction::Sleep => Self::Sleep,
            wit::SystemAction::Restart => Self::Restart,
            wit::SystemAction::ShutDown => Self::ShutDown,
            wit::SystemAction::LogOut => Self::LogOut,
            wit::SystemAction::ToggleDarkMode => Self::ToggleDarkMode,
            wit::SystemAction::EmptyTrash => Self::EmptyTrash,
            wit::SystemAction::StartScreenSaver => Self::StartScreenSaver,
            wit::SystemAction::EjectDisc => Self::EjectDisc,
        }
    }
}

impl From<SystemAction> for wit::SystemAction {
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

wit_error! {
    mirrors wit::SystemActionError;
    /// Why a started action failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum SystemActionError {
        /// The system refused or reported a failure. The text is what it
        /// said.
        Failed(why: String) => "{why}",
        /// A failure no case above names.
        Other(why: String) => "{why}",
    }
}

/// The actions this computer offers, whether the manifest names them or not.
/// Empty where the system offers none.
pub fn available() -> Vec<SystemAction> {
    imports::available().into_iter().map(Into::into).collect()
}

/// Start `action` inside a task and wait until the system took it on. The
/// manifest names the action, and the call follows a user action within 30
/// seconds; otherwise the start is a [`RequestError::Rejected`]. Dropping
/// the future stops the wait, not the action.
pub async fn run(action: SystemAction) -> Result<(), RequestError<SystemActionError>> {
    let started = imports::start(action.into());
    settled(awaited::<Result<(), SystemActionError>>(started).await)
}

#[cfg(test)]
#[path = "system_actions_tests.rs"]
mod tests;
