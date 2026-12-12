// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System Actions Port
//
// The actions of the system itself that the system commands gadget
// lists in the launcher: the session, dark mode, the trash, the
// screen saver and the disc drive.
// =========================================================

/// An action of the system that the launcher can start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// The system actions of this computer.
pub trait SystemActions: Send + Sync {
    /// The actions this system has, in the order the launcher lists them.
    /// The gadget asks once, when it is built.
    fn available(&self) -> Vec<SystemAction>;

    /// Runs `action`. Blocks until the system took it on, and fails with
    /// what the system reported.
    fn run(&self, action: SystemAction) -> anyhow::Result<()>;
}
