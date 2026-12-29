// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::Deserialize;

/// One kind of launchable, as `[permissions] launchables` names it. The names
/// are the cases of the `launchable-kind` enum of the `launchables` host
/// interface, and each is a grant of its own.
///
/// ```toml
/// [permissions]
/// launchables = ["application", "settings-pane"]
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaunchableKind {
    Application,
    SettingsPane,
}

impl LaunchableKind {
    /// Every kind, in the order of the enum.
    pub const ALL: [Self; 2] = [Self::Application, Self::SettingsPane];

    /// The name the manifest writes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::SettingsPane => "settings-pane",
        }
    }
}
