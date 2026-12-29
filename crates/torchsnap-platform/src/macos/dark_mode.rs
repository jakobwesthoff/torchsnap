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

/// Whether `style`, the value of `AppleInterfaceStyle`, stands for the dark
/// appearance. macOS writes `Dark` under this key while that appearance is
/// on, also when it changes by the time of day, and removes the key for the
/// light one.
fn is_dark(style: Option<&str>) -> bool {
    style == Some("Dark")
}

impl DarkMode for MacDarkMode {
    fn is_enabled(&self) -> PlatformResult<bool> {
        let style =
            NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle"));
        Ok(is_dark(style.map(|style| style.to_string()).as_deref()))
    }

    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        run("DarkMode::set_enabled", set_command(enabled)).map(drop)
    }
}

#[cfg(test)]
#[path = "dark_mode_tests.rs"]
mod tests;
