// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where an application lives, by desktop file ID, in the applications
//! folders of the session.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::{ApplicationLookup, PlatformResult};

pub struct DesktopFileLookup {
    /// The folders in priority order, see `LinuxSession::application_folders`.
    folders: Vec<PathBuf>,
}

impl DesktopFileLookup {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self { folders }
    }
}

impl ApplicationLookup for DesktopFileLookup {
    /// A file in a subfolder is not found: its ID has `-` in place of the
    /// `/`, which names no file.
    fn path_for_identifier(&self, identifier: &str) -> PlatformResult<Option<PathBuf>> {
        // A plain file name is its own last component. A separator, `..`,
        // `.` or nothing at all could leave the folder.
        if Path::new(identifier).file_name() != Some(OsStr::new(identifier)) {
            return Ok(None);
        }
        Ok(self
            .folders
            .iter()
            .map(|folder| folder.join(identifier))
            .find(|file| file.is_file()))
    }
}

#[cfg(test)]
#[path = "application_lookup_tests.rs"]
mod tests;
