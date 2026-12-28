// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ejecting a disc with util-linux's `eject`, which unmounts a mounted disc
//! first and opens an empty tray.

use std::path::PathBuf;

use super::Call;
use crate::linux::session::{LinuxSession, find_program};

pub struct Eject {
    program: PathBuf,
    drive: PathBuf,
}

impl Eject {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        Some(Self {
            drive: session.optical_drive.clone()?,
            program: find_program(&session.program_folders, "eject".as_ref())?,
        })
    }

    /// The drive is named: without a name `eject` takes `/dev/cdrom`, which
    /// not every system has.
    pub fn eject_call(&self) -> Call {
        Call::Tool {
            program: self.program.clone(),
            arguments: vec![self.drive.display().to_string()],
        }
    }
}
