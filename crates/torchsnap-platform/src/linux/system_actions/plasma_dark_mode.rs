// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dark mode as KDE's own switch does it. The user picks a global theme
//! (colours, icons, window style and more) for light and one for dark, and
//! the switch applies the one that is not in use.

use std::path::PathBuf;
use std::process::Command;

use super::{Call, plasma};
use crate::PlatformResult;
use crate::linux::session::{LinuxSession, find_program};
use crate::unix::system_tool::run;

/// The themes Plasma takes while the user has picked none.
const BREEZE: &str = "org.kde.breeze.desktop";
const BREEZE_DARK: &str = "org.kde.breezedark.desktop";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlasmaDarkMode {
    kreadconfig: PathBuf,
    apply: PathBuf,
}

/// The theme to apply when `current` is in use.
fn other_theme<'theme>(current: &str, light: &'theme str, dark: &'theme str) -> &'theme str {
    if current == dark { light } else { dark }
}

impl PlasmaDarkMode {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        if !plasma::runs(session) {
            return None;
        }
        let find = |name: &str| find_program(&session.program_folders, name.as_ref());
        Some(Self {
            kreadconfig: find("kreadconfig6")?,
            apply: find("plasma-apply-lookandfeel")?,
        })
    }

    pub fn toggle_call(self) -> Call {
        Call::TogglePlasmaTheme(self)
    }

    /// Reads `key` of the group `KDE` in `kdeglobals`.
    fn read_command(&self, key: &str, default: &str) -> Command {
        let mut command = Command::new(&self.kreadconfig);
        command.args([
            "--file",
            "kdeglobals",
            "--group",
            "KDE",
            "--key",
            key,
            "--default",
            default,
        ]);
        command
    }

    fn apply_command(&self, theme: &str) -> Command {
        let mut command = Command::new(&self.apply);
        command.args(["-a", theme]);
        command
    }

    pub(super) fn toggle(&self, operation: &'static str) -> PlatformResult<()> {
        let read = |key, default| run(operation, self.read_command(key, default));
        let light = read("DefaultLightLookAndFeel", BREEZE)?;
        let dark = read("DefaultDarkLookAndFeel", BREEZE_DARK)?;
        let current = read("LookAndFeelPackage", BREEZE)?;
        run(
            operation,
            self.apply_command(other_theme(&current, &light, &dark)),
        )
        .map(drop)
    }
}

#[cfg(test)]
#[path = "plasma_dark_mode_tests.rs"]
mod tests;
