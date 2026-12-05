// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turning whatever an entry point delivers into archive paths.
//!
//! The settings window sends absolute paths, the OS sends `file://`
//! URLs, and the command line sends paths relative to wherever the
//! user ran it. All of them go through `archive_path`, so the queue
//! only ever sees absolute `*.torchsnap` paths.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where an install request came from. Shown in the review so the
/// user can tell a file they picked from one another app opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallOrigin {
    SettingsPicker,
    SettingsDrop,
    OsOpenFile,
    CommandLine,
}

/// The absolute archive path `input` refers to, or `None` when it is
/// not a `.torchsnap` file or not a path at all (for example an
/// `https://` URL). Relative paths resolve against `cwd`.
pub fn archive_path(input: &OsStr, cwd: &Path) -> Option<PathBuf> {
    let path = match input.to_str() {
        Some(text) if text.contains("://") => {
            let url = url::Url::parse(text).ok()?;
            if url.scheme() != "file" {
                return None;
            }
            url.to_file_path().ok()?
        }
        _ => PathBuf::from(input),
    };

    let is_archive = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("torchsnap"));
    if !is_archive {
        return None;
    }

    Some(if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    })
}

#[cfg(test)]
#[path = "intake_tests.rs"]
mod tests;
