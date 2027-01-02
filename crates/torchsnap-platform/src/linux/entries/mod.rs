// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `.desktop` files of the session's applications folders, read once
//! per scan. Apps (`apps`) and settings panes (`panes`) are two filters
//! over the same entries.
//!
//! A scan reads every file of every folder. In the GNOME test VM that is
//! 111 files and 1.2 MB, read in 181 ms cold and 8 ms warm, so the scan
//! keeps no list between runs.

pub(crate) mod apps;
pub(crate) mod keywords;
pub(crate) mod panes;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use freedesktop_desktop_entry::{DesktopEntry, Iter};

use super::LinuxSession;
use super::session::find_program;

/// The applications folders of a session and what decides which of their
/// entries it shows.
#[derive(Clone, Debug)]
pub struct DesktopEntries {
    /// The folders in priority order: an entry in an earlier one hides an
    /// entry of the same ID in a later one.
    folders: Vec<PathBuf>,
    /// The session's desktops, for `OnlyShowIn` and `NotShowIn`.
    desktops: Vec<String>,
    /// The languages the names are shown in, the preferred one first.
    languages: Vec<String>,
    /// Where a `TryExec` program without a path is looked for.
    program_folders: Vec<PathBuf>,
}

/// One entry a scan found: its desktop file ID and its parsed file.
pub(crate) struct Entry {
    /// The file's path below `applications/` with `/` as `-`, such as
    /// `org.gnome.Nautilus.desktop`.
    pub id: String,
    pub file: DesktopEntry,
}

impl DesktopEntries {
    pub fn from_session(session: &LinuxSession) -> Self {
        Self {
            folders: session.application_folders.clone(),
            desktops: session.desktops.clone(),
            languages: session.languages.clone(),
            program_folders: session.program_folders.clone(),
        }
    }

    pub(crate) fn languages(&self) -> &[String] {
        &self.languages
    }

    /// Every entry this session shows: the first per ID in folder order,
    /// not `Hidden`, shown in the session's desktops and with its
    /// `TryExec` program installed. A file that does not parse is
    /// skipped. Whether an entry is an app or a pane is the caller's
    /// filter.
    pub(crate) fn scan(&self) -> Vec<Entry> {
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for path in Iter::new(self.folders.iter().cloned()) {
            let file = match DesktopEntry::from_path(&path, Some(&self.languages)) {
                Ok(file) => file,
                Err(error) => {
                    log::debug!(path:% = path.display(), reason:% = error; "Skipped the desktop file {}: {error}", path.display());
                    continue;
                }
            };
            let id = format!("{}.desktop", file.appid);
            // A user's copy in an earlier folder replaces the system's,
            // also when the copy is `Hidden` to delete the entry.
            if !seen.insert(id.clone()) {
                continue;
            }
            if !file.hidden() && self.shown_in_session(&file) && self.try_exec_found(&file) {
                entries.push(Entry { id, file });
            }
        }
        entries
    }

    /// `OnlyShowIn` must name one of the session's desktops, `NotShowIn`
    /// none of them.
    fn shown_in_session(&self, file: &DesktopEntry) -> bool {
        let names_a_desktop = |list: Vec<&str>| {
            list.iter().any(|listed| {
                self.desktops
                    .iter()
                    .any(|desktop| desktop.eq_ignore_ascii_case(listed))
            })
        };
        file.only_show_in().is_none_or(names_a_desktop)
            && !file.not_show_in().is_some_and(names_a_desktop)
    }

    /// An entry whose `TryExec` program is missing belongs to an app that
    /// is not installed.
    fn try_exec_found(&self, file: &DesktopEntry) -> bool {
        let Some(program) = file.try_exec().filter(|program| !program.is_empty()) else {
            return true;
        };
        let program = Path::new(program);
        if program.is_absolute() {
            super::session::is_executable(program)
        } else {
            find_program(&self.program_folders, program).is_some()
        }
    }
}

#[cfg(test)]
pub(crate) mod fixture;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
