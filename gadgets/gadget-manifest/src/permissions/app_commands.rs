// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::Deserialize;

/// One of the app's own commands, as `[permissions] app-commands` names
/// it. The names are those of the functions of the `app-commands` host
/// interface, and each is a grant of its own.
///
/// ```toml
/// [permissions]
/// app-commands = ["open-settings", "check-for-updates"]
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppCommand {
    Quit,
    OpenSettings,
    CheckForUpdates,
    OpenDeveloperTools,
}

impl AppCommand {
    /// The name the manifest writes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::OpenSettings => "open-settings",
            Self::CheckForUpdates => "check-for-updates",
            Self::OpenDeveloperTools => "open-developer-tools",
        }
    }
}
