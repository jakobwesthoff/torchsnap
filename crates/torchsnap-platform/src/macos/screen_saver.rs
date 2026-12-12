// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting the screen saver by opening its engine app.

use std::process::Command;

use crate::unix::system_tool::run;
use crate::{PlatformResult, ScreenSaver};

pub struct MacScreenSaver;

/// `open -a ScreenSaverEngine`.
fn start_command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.args(["-a", "ScreenSaverEngine"]);
    command
}

impl ScreenSaver for MacScreenSaver {
    fn start(&self) -> PlatformResult<()> {
        run("ScreenSaver::start", start_command()).map(drop)
    }
}

#[cfg(test)]
#[path = "screen_saver_tests.rs"]
mod tests;
