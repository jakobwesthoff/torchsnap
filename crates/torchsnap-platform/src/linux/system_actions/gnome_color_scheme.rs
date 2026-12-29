// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dark mode through the setting `color-scheme`, which GNOME's own switch
//! writes and GNOME Shell follows.

use std::path::PathBuf;
use std::process::Command;

use crate::PlatformResult;
use crate::linux::session::{LinuxSession, find_program};
use crate::unix::system_tool::run;

const SCHEMA: &str = "org.gnome.desktop.interface";
const KEY: &str = "color-scheme";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GnomeColorScheme {
    gsettings: PathBuf,
}

const DARK: &str = "prefer-dark";

/// Whether `current` is the dark scheme, as `gsettings get` prints it, with
/// its quotes.
fn is_dark(current: &str) -> bool {
    current.trim_matches('\'') == DARK
}

/// The value GNOME's switch writes.
fn scheme(dark: bool) -> &'static str {
    if dark { DARK } else { "default" }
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

    pub(super) fn is_enabled(&self, operation: &'static str) -> PlatformResult<bool> {
        run(operation, self.read_command()).map(|current| is_dark(&current))
    }

    pub(super) fn set_enabled(&self, operation: &'static str, dark: bool) -> PlatformResult<()> {
        run(operation, self.write_command(scheme(dark))).map(drop)
    }
}

#[cfg(test)]
#[path = "gnome_color_scheme_tests.rs"]
mod tests;
