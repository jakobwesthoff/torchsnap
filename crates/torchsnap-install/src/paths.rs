// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Filesystem locations used by gadget install and uninstall.
//!
//! Built once at startup from the app data and cache dirs, so install
//! code never resolves paths itself and tests can point everything at a
//! temp dir.

use std::path::{Path, PathBuf};

use torchsnap_gadget_manifest::GadgetId;

pub const UNINSTALL_MARKER_SUFFIX: &str = ".uninstall";
/// What an uninstall marker holds while the uninstall still removes the
/// gadget's files. A marker that holds it at the next start belongs to an
/// uninstall that a crash cut short, so the start finishes it. A finished
/// uninstall leaves the marker empty, which lets an archive installed
/// afterwards survive the start.
pub const UNINSTALL_UNFINISHED: &[u8] = b"removing";
const ARCHIVE_SUFFIX: &str = ".torchsnap";

#[derive(Debug, Clone)]
pub struct InstallPaths {
    /// The app data directory every other path sits in.
    pub app_data_dir: PathBuf,
    /// `<app_data_dir>/gadgets/`, the user gadget root that startup
    /// discovery scans.
    pub gadgets_dir: PathBuf,
    /// The app cache directory, which holds the compiled code and the
    /// cached icons of every gadget.
    pub app_cache_dir: PathBuf,
    /// Marker that makes the next start open Settings on the Gadgets
    /// section, written by "Restart now".
    pub reopen_settings_marker: PathBuf,
}

impl InstallPaths {
    pub fn new(app_data_dir: &Path, app_cache_dir: &Path) -> Self {
        Self {
            app_data_dir: app_data_dir.to_path_buf(),
            gadgets_dir: app_data_dir.join("gadgets"),
            app_cache_dir: app_cache_dir.to_path_buf(),
            reopen_settings_marker: app_data_dir.join(".reopen-gadget-settings"),
        }
    }

    /// The archive form of a user gadget, `gadgets/<id>.torchsnap`.
    pub fn archive(&self, gadget_id: &GadgetId) -> PathBuf {
        self.gadgets_dir
            .join(format!("{gadget_id}{ARCHIVE_SUFFIX}"))
    }

    /// The directory form of a user gadget, `gadgets/<id>/`. Install
    /// never creates it; it exists only when placed there by hand.
    pub fn directory(&self, gadget_id: &GadgetId) -> PathBuf {
        self.gadgets_dir.join(gadget_id.as_str())
    }

    /// The id of the gadget whose archive `path` is, when `path` is
    /// exactly `<gadgets_dir>/<id>.torchsnap` with a valid id.
    ///
    /// A failed load reports the path it came from, not an id, and the
    /// loader does not require the file stem to be the manifest's id. The
    /// check is on the path alone, without file access, so a view can ask
    /// it while drawing; the uninstall repeats the checks that need the
    /// registry and the disk.
    pub fn unloaded_archive_id(&self, path: &Path) -> Option<GadgetId> {
        if path.parent()? != self.gadgets_dir {
            return None;
        }
        let stem = path.file_name()?.to_str()?.strip_suffix(ARCHIVE_SUFFIX)?;
        GadgetId::new(stem).ok()
    }

    /// The gadget's state tree, its
    /// [`torchsnap_base::app_dirs::gadget_home_dir`].
    pub fn home(&self, gadget_id: &GadgetId) -> PathBuf {
        torchsnap_base::app_dirs::gadget_home_dir(&self.app_data_dir, gadget_id)
    }

    /// The gadget's compiled code, `<app cache>/compile-cache/<id>/`.
    pub fn compile_cache(&self, gadget_id: &GadgetId) -> PathBuf {
        torchsnap_base::app_dirs::compile_cache_dir(&self.app_cache_dir, gadget_id)
    }

    /// The icons the host cached for the gadget, `<app cache>/icons/<id>/`.
    pub fn icon_cache(&self, gadget_id: &GadgetId) -> PathBuf {
        torchsnap_base::app_dirs::icon_cache_dir(&self.app_cache_dir).join(gadget_id.as_str())
    }

    /// Marker left by uninstall, `gadgets/.<id>.uninstall`. The leading
    /// dot keeps it out of startup discovery.
    pub fn uninstall_marker(&self, gadget_id: &GadgetId) -> PathBuf {
        self.gadgets_dir
            .join(format!(".{gadget_id}{UNINSTALL_MARKER_SUFFIX}"))
    }
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
