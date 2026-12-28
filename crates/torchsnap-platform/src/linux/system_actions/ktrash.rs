// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Emptying the trash with KDE's own tool, as `gio` does not know the trash
//! without GNOME's file system layer.

use std::path::PathBuf;

use super::{Call, plasma};
use crate::linux::session::{LinuxSession, find_program};

pub struct Ktrash {
    program: PathBuf,
}

impl Ktrash {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        if !plasma::runs(session) {
            return None;
        }
        Some(Self {
            program: find_program(&session.program_folders, "ktrash6".as_ref())?,
        })
    }

    pub fn empty_call(&self) -> Call {
        Call::Tool {
            program: self.program.clone(),
            arguments: vec!["--empty".to_owned()],
        }
    }
}
