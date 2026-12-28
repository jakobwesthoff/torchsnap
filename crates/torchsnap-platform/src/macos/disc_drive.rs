// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ejecting a disc through `drutil`. With no disc in the drive, `drutil
//! eject` opens the tray.

use std::process::Command;

use crate::unix::system_tool::run;
use crate::{DiscDrive, PlatformResult};

pub struct MacDiscDrive;

/// `drutil eject`.
fn eject_command() -> Command {
    let mut command = Command::new("/usr/bin/drutil");
    command.arg("eject");
    command
}

impl DiscDrive for MacDiscDrive {
    fn eject(&self) -> PlatformResult<()> {
        run("DiscDrive::eject", eject_command()).map(drop)
    }
}

#[cfg(test)]
#[path = "disc_drive_tests.rs"]
mod tests;
