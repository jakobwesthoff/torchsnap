// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Applications folders under a temp folder, for the tests of the scan
//! and of what is built on it.

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use super::DesktopEntries;

pub(crate) struct Folders {
    pub root: tempfile::TempDir,
}

impl Folders {
    pub fn new() -> Self {
        Self {
            root: tempfile::tempdir().expect("a temp dir"),
        }
    }

    /// The applications folder of the data folder `data`, such as
    /// `user` or `system`.
    pub fn applications(&self, data: &str) -> PathBuf {
        self.root.path().join(data).join("applications")
    }

    /// Writes the desktop file `relative` below the applications folder of
    /// `data` with the lines of its `[Desktop Entry]` group, and returns its
    /// path.
    pub fn write(&self, data: &str, relative: &str, lines: &[&str]) -> PathBuf {
        let path = self.applications(data).join(relative);
        std::fs::create_dir_all(path.parent().expect("a file has a folder"))
            .expect("create the folders");
        let mut text = String::from("[Desktop Entry]\n");
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
        std::fs::write(&path, text).expect("write the desktop file");
        path
    }

    /// Writes an executable program `name` into the `bin` folder.
    pub fn program(&self, name: &str) -> PathBuf {
        let path = self.bin().join(name);
        std::fs::create_dir_all(self.bin()).expect("create the folder");
        std::fs::write(&path, "#!/bin/sh\n").expect("write the program");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("make it executable");
        path
    }

    pub fn bin(&self) -> PathBuf {
        self.root.path().join("bin")
    }

    /// The entries of the data folders `data` in this order, in a session
    /// of `desktops` that reads `languages`.
    pub fn entries(&self, data: &[&str], desktops: &[&str], languages: &[&str]) -> DesktopEntries {
        DesktopEntries {
            folders: data.iter().map(|data| self.applications(data)).collect(),
            desktops: desktops
                .iter()
                .map(|desktop| (*desktop).to_owned())
                .collect(),
            languages: languages
                .iter()
                .map(|language| (*language).to_owned())
                .collect(),
            program_folders: vec![self.bin()],
        }
    }
}

/// The lines of an app entry named `name`.
pub(crate) fn app(name: &str) -> Vec<String> {
    vec![
        "Type=Application".to_owned(),
        format!("Name={name}"),
        "Exec=true".to_owned(),
    ]
}

/// `lines` as the slice `Folders::write` takes.
pub(crate) fn as_lines(lines: &[String]) -> Vec<&str> {
    lines.iter().map(String::as_str).collect()
}

/// Whether `path` lies below `folder`.
pub(crate) fn is_below(path: &Path, folder: &Path) -> bool {
    path.starts_with(folder)
}
