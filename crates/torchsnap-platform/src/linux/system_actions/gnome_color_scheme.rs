// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dark mode through the setting `color-scheme`, which GNOME's own switch
//! writes and GNOME Shell follows.

use std::path::PathBuf;
use std::process::Command;

use super::Call;
use crate::PlatformResult;
use crate::linux::session::{LinuxSession, find_program};
use crate::unix::system_tool::run;

const SCHEMA: &str = "org.gnome.desktop.interface";
const KEY: &str = "color-scheme";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GnomeColorScheme {
    gsettings: PathBuf,
}

/// The value GNOME's switch writes to leave `current`, as `gsettings get`
/// prints it, with its quotes.
fn other_scheme(current: &str) -> &'static str {
    if current.trim_matches('\'') == "prefer-dark" {
        "default"
    } else {
        "prefer-dark"
    }
}

impl GnomeColorScheme {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        if !session.bus_names.contains("org.gnome.Shell") {
            return None;
        }
        Some(Self {
            gsettings: find_program(&session.program_folders, "gsettings".as_ref())?,
        })
    }

    #[cfg(test)]
    pub(in crate::linux) fn gsettings(&self) -> &std::path::Path {
        &self.gsettings
    }

    pub fn toggle_call(self) -> Call {
        Call::ToggleColorScheme(self)
    }

    fn read_command(&self) -> Command {
        let mut command = Command::new(&self.gsettings);
        command.args(["get", SCHEMA, KEY]);
        command
    }

    fn write_command(&self, scheme: &str) -> Command {
        let mut command = Command::new(&self.gsettings);
        command.args(["set", SCHEMA, KEY, scheme]);
        command
    }

    pub(super) fn toggle(&self, operation: &'static str) -> PlatformResult<()> {
        let current = run(operation, self.read_command())?;
        run(operation, self.write_command(other_scheme(&current))).map(drop)
    }
}

#[cfg(test)]
#[path = "gnome_color_scheme_tests.rs"]
mod tests;
