// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The session through the system's own tools. Restart, shut down and log
//! out are commands of System Events. Sleep goes through `pmset`, which
//! needs no consent to control another app. Locking turns the display off,
//! which locks the screen when the system asks for the password once the
//! display is off, as it does by default.

use std::process::Command;

use super::apple_script::apple_script;
use crate::unix::system_tool::run;
use crate::{PlatformResult, UserSession};

pub struct MacUserSession;

/// `pmset displaysleepnow`.
fn lock_screen_command() -> Command {
    let mut command = Command::new("/usr/bin/pmset");
    command.arg("displaysleepnow");
    command
}

/// `pmset sleepnow`.
fn sleep_command() -> Command {
    let mut command = Command::new("/usr/bin/pmset");
    command.arg("sleepnow");
    command
}

/// The AppleScript that hands `request` to System Events.
fn system_events(request: &str) -> Command {
    apple_script(&format!(r#"tell application "System Events" to {request}"#))
}

fn restart_command() -> Command {
    system_events("restart")
}

fn shut_down_command() -> Command {
    system_events("shut down")
}

fn log_out_command() -> Command {
    system_events("log out")
}

impl UserSession for MacUserSession {
    fn lock_screen(&self) -> PlatformResult<()> {
        run("UserSession::lock_screen", lock_screen_command()).map(drop)
    }

    fn sleep(&self) -> PlatformResult<()> {
        run("UserSession::sleep", sleep_command()).map(drop)
    }

    fn restart(&self) -> PlatformResult<()> {
        run("UserSession::restart", restart_command()).map(drop)
    }

    fn shut_down(&self) -> PlatformResult<()> {
        run("UserSession::shut_down", shut_down_command()).map(drop)
    }

    fn log_out(&self) -> PlatformResult<()> {
        run("UserSession::log_out", log_out_command()).map(drop)
    }
}

#[cfg(test)]
#[path = "user_session_tests.rs"]
mod tests;
