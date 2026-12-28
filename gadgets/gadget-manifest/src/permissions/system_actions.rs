// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::Deserialize;

/// One action of the computer, as `[permissions] system-actions` names it.
/// The names are the cases of the `system-action` enum of the
/// `system-actions` host interface, and each is a grant of its own.
///
/// ```toml
/// [permissions]
/// system-actions = ["lock-screen", "sleep"]
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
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
    /// Every action, in the order of the enum.
    pub const ALL: [Self; 9] = [
        Self::LockScreen,
        Self::Sleep,
        Self::Restart,
        Self::ShutDown,
        Self::LogOut,
        Self::ToggleDarkMode,
        Self::EmptyTrash,
        Self::StartScreenSaver,
        Self::EjectDisc,
    ];

    /// The name the manifest writes.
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
