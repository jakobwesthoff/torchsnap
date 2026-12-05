// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Filesystem locations used by gadget install and uninstall.
//!
//! Built once at startup from the app data dir, so install code never
//! resolves paths itself and tests can point everything at a temp dir.

use std::path::{Path, PathBuf};

use crate::wasm::manifest::validate_gadget_id;

pub const UNINSTALL_MARKER_SUFFIX: &str = ".uninstall";
const ARCHIVE_SUFFIX: &str = ".torchsnap";
pub const BACKUP_SUFFIX: &str = ".torchsnap.prev";

#[derive(Debug, Clone)]
pub struct InstallPaths {
    /// The app data directory every other path sits in.
    pub app_data_dir: PathBuf,
    /// `<app_data_dir>/gadgets/`, the user gadget root that startup
    /// discovery scans.
    pub gadgets_dir: PathBuf,
    /// `<app_data_dir>/gadget-home/`, one state tree per gadget id.
    pub gadget_home_dir: PathBuf,
    /// Marker that makes the next start open Settings on the Gadgets
    /// section, written by "Restart now".
    pub reopen_settings_marker: PathBuf,
}

impl InstallPaths {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            app_data_dir: app_data_dir.to_path_buf(),
            gadgets_dir: app_data_dir.join("gadgets"),
            gadget_home_dir: app_data_dir.join("gadget-home"),
            reopen_settings_marker: app_data_dir.join(".reopen-gadget-settings"),
        }
    }

    /// The archive form of a user gadget, `gadgets/<id>.torchsnap`.
    pub fn archive(&self, gadget_id: &str) -> PathBuf {
        self.gadgets_dir
            .join(format!("{gadget_id}{ARCHIVE_SUFFIX}"))
    }

    /// The directory form of a user gadget, `gadgets/<id>/`. Install
    /// never creates it; it exists only when placed there by hand.
    pub fn directory(&self, gadget_id: &str) -> PathBuf {
        self.gadgets_dir.join(gadget_id)
    }

    /// The id of the gadget whose archive `path` is, when `path` is
    /// exactly `<gadgets_dir>/<id>.torchsnap` with a valid id.
    ///
    /// A failed load reports the path it came from, not an id, and the
    /// loader does not require the file stem to be the manifest's id. The
    /// check is on the path alone, without file access, so a view can ask
    /// it while drawing; the uninstall repeats the checks that need the
    /// registry and the disk.
    pub fn unloaded_archive_id(&self, path: &Path) -> Option<String> {
        if path.parent()? != self.gadgets_dir {
            return None;
        }
        let stem = path.file_name()?.to_str()?.strip_suffix(ARCHIVE_SUFFIX)?;
        validate_gadget_id(stem).ok()?;
        Some(stem.to_owned())
    }

    /// The gadget's state tree, `gadget-home/<id>/`.
    pub fn home(&self, gadget_id: &str) -> PathBuf {
        self.gadget_home_dir.join(gadget_id)
    }

    /// Copy of the archive that was replaced in this session,
    /// `gadgets/.<id>.torchsnap.prev`, kept so the replace can be
    /// undone. The leading dot keeps it out of startup discovery.
    pub fn backup(&self, gadget_id: &str) -> PathBuf {
        self.gadgets_dir
            .join(format!(".{gadget_id}{BACKUP_SUFFIX}"))
    }

    /// Marker left by uninstall, `gadgets/.<id>.uninstall`. The leading
    /// dot keeps it out of startup discovery.
    pub fn uninstall_marker(&self, gadget_id: &str) -> PathBuf {
        self.gadgets_dir
            .join(format!(".{gadget_id}{UNINSTALL_MARKER_SUFFIX}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_derive_from_the_app_data_dir() {
        let paths = InstallPaths::new(Path::new("/data"));

        assert_eq!(
            paths.archive("weather"),
            Path::new("/data/gadgets/weather.torchsnap")
        );
        assert_eq!(
            paths.directory("weather"),
            Path::new("/data/gadgets/weather")
        );
        assert_eq!(
            paths.home("weather"),
            Path::new("/data/gadget-home/weather")
        );
        assert_eq!(
            paths.backup("weather"),
            Path::new("/data/gadgets/.weather.torchsnap.prev")
        );
        assert_eq!(
            paths.uninstall_marker("weather"),
            Path::new("/data/gadgets/.weather.uninstall")
        );
        assert_eq!(
            paths.reopen_settings_marker,
            Path::new("/data/.reopen-gadget-settings")
        );
    }

    #[test]
    fn the_id_of_an_archive_in_the_gadgets_directory_is_its_file_stem() {
        let paths = InstallPaths::new(Path::new("/data"));

        assert_eq!(
            paths.unloaded_archive_id(Path::new("/data/gadgets/weather.torchsnap")),
            Some("weather".to_owned())
        );
        assert_eq!(
            paths.unloaded_archive_id(&paths.archive("tide-table-2")),
            Some("tide-table-2".to_owned())
        );
    }

    #[test]
    fn a_path_that_is_not_exactly_an_archive_of_the_gadgets_directory_has_no_id() {
        let paths = InstallPaths::new(Path::new("/data"));

        for refused in [
            "/elsewhere/gadgets/weather.torchsnap",
            "/data/weather.torchsnap",
            "/data/gadgets/sub/weather.torchsnap",
            "/data/gadgets/../gadgets/weather.torchsnap",
            "/data/gadgets/../weather.torchsnap",
            "/data/gadgets/weather.zip",
            "/data/gadgets/weather",
            "/data/gadgets/weather.TORCHSNAP",
            "/data/gadgets/.weather.torchsnap",
            "/data/gadgets/.weather.torchsnap.prev",
            "/data/gadgets/.weather.torchsnap.tmp",
            "/data/gadgets/.torchsnap",
            "/data/gadgets/Weather.torchsnap",
            "/data/gadgets/weather_2.torchsnap",
            "/data/gadgets/we.ather.torchsnap",
            "/data/gadgets/",
            "gadgets/weather.torchsnap",
            "weather.torchsnap",
            "",
        ] {
            assert_eq!(
                paths.unloaded_archive_id(Path::new(refused)),
                None,
                "{refused:?}"
            );
        }
    }
}
