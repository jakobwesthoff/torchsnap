// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Emptying the trash with `gio`, which needs GNOME's file system layer
//! (gvfs) to know the trash.

use std::path::PathBuf;

use super::Call;
use crate::linux::session::LinuxSession;

pub struct GioTrash {
    gio: PathBuf,
}

impl GioTrash {
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        Some(Self {
            gio: session.gio.clone()?,
        })
    }

    pub fn empty_call(&self) -> Call {
        Call::Tool {
            program: self.gio.clone(),
            arguments: vec!["trash".to_owned(), "--empty".to_owned()],
        }
    }
}
