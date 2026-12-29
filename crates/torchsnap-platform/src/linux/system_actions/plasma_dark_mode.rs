// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dark mode as KDE's own switch does it. The user picks a global theme
//! (colours, icons, window style and more) for light and one for dark, and
//! the switch applies one of the two.

use std::path::PathBuf;
use std::process::Command;

use super::plasma;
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

    fn dark_theme(&self, operation: &'static str) -> PlatformResult<String> {
        run(
            operation,
            self.read_command("DefaultDarkLookAndFeel", BREEZE_DARK),
        )
    }

    pub(super) fn is_enabled(&self, operation: &'static str) -> PlatformResult<bool> {
        let current = run(operation, self.read_command("LookAndFeelPackage", BREEZE))?;
        Ok(current == self.dark_theme(operation)?)
    }

    pub(super) fn set_enabled(&self, operation: &'static str, dark: bool) -> PlatformResult<()> {
        let theme = if dark {
            self.dark_theme(operation)?
        } else {
            run(
                operation,
                self.read_command("DefaultLightLookAndFeel", BREEZE),
            )?
        };
        run(operation, self.apply_command(&theme)).map(drop)
    }
}

#[cfg(test)]
#[path = "plasma_dark_mode_tests.rs"]
mod tests;
