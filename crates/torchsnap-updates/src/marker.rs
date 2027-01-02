// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `.show-launcher-after-update` marker.
//!
//! An install writes it just before the app quits. The next start takes
//! it and shows the launcher once, so the user sees Torchsnap came back.
//! The file name is the one 0.16.x writes and reads, so either
//! generation finishes the other's update.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::Context;

const MARKER_FILE: &str = ".show-launcher-after-update";

fn marker_path(data_dir: &Path) -> PathBuf {
    data_dir.join(MARKER_FILE)
}

/// Leaves the marker for the next start. Creates `data_dir` when it does
/// not exist yet.
pub fn write(data_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir).context("create the app data directory")?;
    std::fs::write(marker_path(data_dir), b"").context("write the show-launcher marker")
}

/// Removes the marker and reports whether it was there, so one update
/// shows the launcher exactly once.
///
/// A marker that exists but cannot be removed counts as absent: showing
/// the launcher on every start until the file goes away would be worse
/// than missing it once.
pub fn take(data_dir: &Path) -> bool {
    match std::fs::remove_file(marker_path(data_dir)) {
        Ok(()) => true,
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => {
            log::warn!(reason:% = e; "Could not remove the show-launcher marker: {e}");
            false
        }
    }
}

#[cfg(test)]
#[path = "marker_tests.rs"]
mod tests;
