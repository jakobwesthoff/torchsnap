// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Locking the screen with XFCE's `xflock4`. logind only asks the session to
//! lock and reports success when nothing listens, as on an XFCE without a
//! screen locker. `xflock4` fails there.

use std::path::PathBuf;

use super::{Call, xfce_session::XfceSessionManager};
use crate::linux::session::{LinuxSession, find_program};

pub struct Xflock {
    program: PathBuf,
}

impl Xflock {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        if !XfceSessionManager::runs(session) {
            return None;
        }
        Some(Self {
            program: find_program(&session.program_folders, "xflock4".as_ref())?,
        })
    }

    pub fn lock_call(&self) -> Call {
        Call::Tool {
            program: self.program.clone(),
            arguments: Vec::new(),
        }
    }
}
