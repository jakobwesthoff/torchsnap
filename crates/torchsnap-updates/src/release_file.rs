// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The file of a release that a user downloads by hand: which one belongs
//! to the running install, and its address for a version.
//!
//! A change of where releases are downloaded from is made here. The names
//! of the files are those `just/release.just` publishes.

use std::path::{Path, PathBuf};

use semver::Version;

use super::target::{Architecture, UpdateTarget};

/// Below it, every release has a directory `v<version>` with its files.
const DOWNLOADS: &str = "https://github.com/jakobwesthoff/torchsnap/releases/download";

/// How a Linux install of Torchsnap was shipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxPackage {
    AppImage,
    /// Installed from the tarball. A copy someone built from the sources
    /// counts as one too, since nothing tells it apart.
    Tarball,
}

impl LinuxPackage {
    /// The package of this process.
    pub(crate) fn running() -> Self {
        // The AppImage runtime sets `APPDIR` to where it mounted the image.
        // The executable's path comes with its links resolved, so the
        // directory's has to as well.
        let app_dir = std::env::var_os("APPDIR")
            .map(PathBuf::from)
            .map(|directory| directory.canonicalize().unwrap_or(directory));
        match std::env::current_exe() {
            Ok(executable) => Self::of(&executable, app_dir.as_deref()),
            Err(error) => {
                log::warn!(
                    reason:% = error;
                    "Could not read the path of the executable, so the download is the \
                     tarball: {error}"
                );
                Self::Tarball
            }
        }
    }

    /// The package of `executable`, which runs with `app_dir` as `APPDIR`.
    ///
    /// The variable alone proves nothing: a program started from another
    /// AppImage inherits it. So only an executable below that directory is
    /// an AppImage.
    fn of(executable: &Path, app_dir: Option<&Path>) -> Self {
        // Every path starts with the empty one.
        let inside = app_dir.is_some_and(|directory| {
            !directory.as_os_str().is_empty() && executable.starts_with(directory)
        });
        if inside {
            Self::AppImage
        } else {
            Self::Tarball
        }
    }
}

/// The name of the file a user of `target` downloads.
fn file_name(target: UpdateTarget) -> String {
    match target {
        // The one disk image is that of Apple silicon (ADR 24).
        UpdateTarget::Mac { .. } => "Torchsnap.dmg".to_owned(),
        UpdateTarget::Linux { arch, package } => {
            let arch = Architecture::name(arch);
            match package {
                LinuxPackage::AppImage => format!("Torchsnap-{arch}.AppImage"),
                LinuxPackage::Tarball => format!("Torchsnap-{arch}.tar.gz"),
            }
        }
    }
}

/// Where a user of `target` downloads `version`.
pub fn download_url(target: UpdateTarget, version: &Version) -> String {
    format!("{DOWNLOADS}/v{version}/{}", file_name(target))
}

#[cfg(test)]
#[path = "release_file_tests.rs"]
mod tests;
