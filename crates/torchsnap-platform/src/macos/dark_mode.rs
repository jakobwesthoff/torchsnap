// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dark mode as the appearance preferences of System Events hold it.
//! Switching is one script that sets the opposite of the current value.

use std::process::Command;

use super::apple_script::apple_script;
use crate::unix::system_tool::run;
use crate::{DarkMode, PlatformError, PlatformResult};

pub struct MacDarkMode;

/// The AppleScript that runs `statement` on the appearance preferences.
fn appearance(statement: &str) -> Command {
    apple_script(&format!(
        r#"tell application "System Events" to tell appearance preferences to {statement}"#
    ))
}

/// Reads the answer of `get dark mode`, which AppleScript prints as
/// `true` or `false`.
fn parse_enabled(answer: &str) -> PlatformResult<bool> {
    match answer {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(PlatformError::failed(
            "DarkMode::is_enabled",
            format!("System Events answered {other:?}"),
        )),
    }
}

impl DarkMode for MacDarkMode {
    fn is_enabled(&self) -> PlatformResult<bool> {
        let answer = run("DarkMode::is_enabled", appearance("get dark mode"))?;
        parse_enabled(&answer)
    }

    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        run(
            "DarkMode::set_enabled",
            appearance(&format!("set dark mode to {enabled}")),
        )
        .map(drop)
    }

    fn toggle(&self) -> PlatformResult<()> {
        run(
            "DarkMode::toggle",
            appearance("set dark mode to not dark mode"),
        )
        .map(drop)
    }
}

#[cfg(test)]
#[path = "dark_mode_tests.rs"]
mod tests;
