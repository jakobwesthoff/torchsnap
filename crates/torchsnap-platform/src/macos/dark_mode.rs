// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dark mode. It is read from the user's preferences, which needs no
//! permission, and set through System Events, which asks for the user's
//! consent the first time.

use std::process::Command;

use objc2_foundation::{NSUserDefaults, ns_string};

use super::apple_script::apple_script;
use crate::unix::system_tool::run;
use crate::{DarkMode, PlatformResult};

pub struct MacDarkMode;

/// The AppleScript that sets the appearance preference.
fn set_command(enabled: bool) -> Command {
    apple_script(&format!(
        r#"tell application "System Events" to tell appearance preferences to set dark mode to {enabled}"#
    ))
}

impl DarkMode for MacDarkMode {
    /// macOS writes `Dark` under this key while the dark appearance is on,
    /// also when it changes by the time of day, and removes the key for the
    /// light one.
    fn is_enabled(&self) -> PlatformResult<bool> {
        let style =
            NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle"));
        Ok(style.is_some_and(|style| style.to_string() == "Dark"))
    }

    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        run("DarkMode::set_enabled", set_command(enabled)).map(drop)
    }
}

#[cfg(test)]
#[path = "dark_mode_tests.rs"]
mod tests;
