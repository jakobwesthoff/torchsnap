// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ejecting a disc with util-linux's `eject`, which unmounts a mounted disc
//! first and opens an empty tray.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::Call;
use crate::linux::session::{LinuxSession, find_program};
use crate::unix::system_tool::run;
use crate::{PlatformError, PlatformResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eject {
    program: PathBuf,
}

/// The device of the first drive for optical discs, which the kernel
/// names `sr0`, `sr1` and so on below `block_devices`.
fn optical_drive(block_devices: &Path) -> Option<PathBuf> {
    std::fs::read_dir(block_devices)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("sr"))
        .min()
        .map(|name| Path::new("/dev").join(name))
}

impl Eject {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        Some(Self {
            program: find_program(&session.program_folders, "eject".as_ref())?,
        })
    }

    pub fn eject_call(self) -> Call {
        Call::Eject(self)
    }

    /// The drive is named: without a name `eject` takes `/dev/cdrom`, which
    /// not every system has.
    fn command(&self, drive: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command.arg(drive);
        command
    }

    /// Looks for the drive below `block_devices` each time, so a drive
    /// plugged in while Torchsnap runs works at once.
    pub(super) fn run(&self, operation: &'static str, block_devices: &Path) -> PlatformResult<()> {
        let drive = optical_drive(block_devices).ok_or_else(|| {
            PlatformError::failed(operation, "This computer has no optical drive")
        })?;
        run(operation, self.command(&drive)).map(drop)
    }
}

#[cfg(test)]
#[path = "eject_tests.rs"]
mod tests;
