// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the running copy of Torchsnap can replace itself.
//!
//! Ported from `src-tauri/src/updates/location.rs` (as of `bdbeda47`),
//! applied to the bundle path rather than the executable path, plus the
//! check that the path is an `.app` at all.
//!
//! The updater replaces the `.app` that contains the running
//! executable. Two places cannot be updated in a way that helps the
//! user: a copy started straight from the mounted DMG, which is
//! read-only, and a copy macOS runs from a randomized App Translocation
//! path because it was opened from where it was downloaded; replacing
//! that copy would leave the one the user sees untouched.

use std::path::Path;

/// Why the running copy cannot replace itself where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationProblem {
    /// The executable is not inside an `.app` bundle.
    NotInBundle,
    /// Running from a mounted disk image under `/Volumes/`.
    DiskImage,
    /// Running from an App Translocation path.
    Translocated,
}

impl LocationProblem {
    /// The sentence the update window shows in place of the install
    /// button.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotInBundle => {
                "Torchsnap is not running from an app bundle and cannot update itself. \
                 Download the new version instead."
            }
            Self::DiskImage => {
                "Torchsnap is running straight from the disk image and cannot update itself \
                 there. Move it to the Applications folder, or download the new version."
            }
            Self::Translocated => {
                "macOS runs this copy of Torchsnap from a temporary location, so it cannot \
                 update itself. Move Torchsnap to the Applications folder and open it from \
                 there, or download the new version."
            }
        }
    }
}

/// Why the bundle at `bundle` cannot replace itself, if it cannot.
/// `bundle` is the path `BundleSwap::locate` returned.
pub fn install_location_problem(bundle: &Path) -> Option<LocationProblem> {
    if bundle
        .extension()
        .is_none_or(|extension| extension != "app")
    {
        return Some(LocationProblem::NotInBundle);
    }
    if bundle
        .components()
        .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Some(LocationProblem::Translocated);
    }
    if bundle.starts_with("/Volumes") {
        return Some(LocationProblem::DiskImage);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applications_folder_is_fine() {
        let bundle = Path::new("/Applications/Torchsnap.app");
        assert_eq!(install_location_problem(bundle), None);
    }

    #[test]
    fn user_applications_folder_is_fine() {
        let bundle = Path::new("/Users/someone/Applications/Torchsnap.app");
        assert_eq!(install_location_problem(bundle), None);
    }

    #[test]
    fn mounted_dmg_is_a_disk_image() {
        let bundle = Path::new("/Volumes/Torchsnap/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle),
            Some(LocationProblem::DiskImage)
        );
    }

    #[test]
    fn translocated_copy_is_detected() {
        let bundle =
            Path::new("/private/var/folders/xy/abc/T/AppTranslocation/1234-ABCD/d/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle),
            Some(LocationProblem::Translocated)
        );
    }

    #[test]
    fn a_folder_merely_named_like_volumes_is_fine() {
        let bundle = Path::new("/Users/someone/Volumes/Torchsnap.app");
        assert_eq!(install_location_problem(bundle), None);
    }

    #[test]
    fn a_path_that_is_no_app_bundle_cannot_update_itself() {
        for path in [
            "/Users/someone/torchsnap/target/debug",
            "/Applications/Torchsnap",
            "/Applications/Torchsnap.app/Contents/MacOS",
        ] {
            assert_eq!(
                install_location_problem(Path::new(path)),
                Some(LocationProblem::NotInBundle),
                "{path}"
            );
        }
    }
}
