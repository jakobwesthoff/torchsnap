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
//!
//! Every mounted volume, a second drive included, sits under `/Volumes`.
//! A bundle there cannot update itself only when its volume is read-only,
//! so an app installed on an external drive updates itself. A read-only
//! volume that is a mounted disk image gets its own sentence, and any
//! other read-only volume, a network share for one, a neutral one.

use std::path::Path;

/// Why the running copy cannot replace itself where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationProblem {
    /// The executable is not inside an `.app` bundle.
    NotInBundle,
    /// Running from a mounted disk image: a read-only volume under
    /// `/Volumes/` that the system reports as a disk image. A writable
    /// image is not recognised.
    DiskImage,
    /// Running from a read-only volume under `/Volumes/` that is no disk
    /// image, such as a network share.
    ReadOnlyVolume,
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
            Self::ReadOnlyVolume => {
                "Torchsnap runs from a read-only volume. Move it to Applications to update."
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
/// `bundle` is the path `BundleSwap::locate` returned. The volume is asked
/// through `volume_is_read_only`, and only for a path under `/Volumes`.
/// `volume_is_disk_image` is asked only after that answered yes.
pub fn install_location_problem(
    bundle: &Path,
    volume_is_read_only: impl FnOnce() -> bool,
    volume_is_disk_image: impl FnOnce() -> bool,
) -> Option<LocationProblem> {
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
    // The prefix keeps the common case, an app in an Applications folder,
    // from asking the system anything. A second drive is mounted under
    // /Volumes too, and an app there can update itself.
    if bundle.starts_with("/Volumes") && volume_is_read_only() {
        return Some(if volume_is_disk_image() {
            LocationProblem::DiskImage
        } else {
            LocationProblem::ReadOnlyVolume
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// The answer of a volume that is mounted writable.
    fn writable() -> bool {
        false
    }

    /// A probe that must stay unused: the path alone settles the case.
    fn never_asked() -> bool {
        panic!("the volume was asked although the path settles the case");
    }

    #[test]
    fn applications_folder_is_fine() {
        let bundle = Path::new("/Applications/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, never_asked, never_asked),
            None
        );
    }

    #[test]
    fn user_applications_folder_is_fine() {
        let bundle = Path::new("/Users/someone/Applications/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, never_asked, never_asked),
            None
        );
    }

    #[test]
    fn a_read_only_disk_image_under_volumes_is_a_disk_image() {
        let bundle = Path::new("/Volumes/Torchsnap/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, || true, || true),
            Some(LocationProblem::DiskImage)
        );
    }

    #[test]
    fn a_read_only_volume_that_is_no_disk_image_has_its_own_problem() {
        let bundle = Path::new("/Volumes/media/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, || true, || false),
            Some(LocationProblem::ReadOnlyVolume)
        );
    }

    #[test]
    fn the_disk_image_is_asked_only_about_a_read_only_volume_under_volumes() {
        for (path, read_only) in [
            ("/Applications/Torchsnap.app", true),
            ("/Volumes/SSD/Torchsnap.app", false),
        ] {
            let asked = Cell::new(0);
            let probe = || {
                asked.set(asked.get() + 1);
                true
            };
            install_location_problem(Path::new(path), || read_only, probe);
            assert_eq!(asked.get(), 0, "{path}");
        }
        let asked = Cell::new(0);
        let probe = || {
            asked.set(asked.get() + 1);
            true
        };
        install_location_problem(
            Path::new("/Volumes/Torchsnap/Torchsnap.app"),
            || true,
            probe,
        );
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn the_read_only_volume_text_names_no_disk_image() {
        let message = LocationProblem::ReadOnlyVolume.message();
        assert_eq!(
            message,
            "Torchsnap runs from a read-only volume. Move it to Applications to update."
        );
        assert!(!message.contains("disk image"));
    }

    #[test]
    fn the_not_in_bundle_text_sends_the_user_to_the_download() {
        let message = LocationProblem::NotInBundle.message();
        assert_eq!(
            message,
            "Torchsnap is not running from an app bundle and cannot update itself. \
             Download the new version instead."
        );
        assert!(!message.contains("disk image"));
    }

    #[test]
    fn an_app_on_a_writable_external_volume_is_fine() {
        let bundle = Path::new("/Volumes/SSD/Applications/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, writable, never_asked),
            None
        );
    }

    #[test]
    fn the_volume_is_asked_exactly_once_for_a_path_under_volumes() {
        let asked = Cell::new(0);
        let probe = || {
            asked.set(asked.get() + 1);
            false
        };
        install_location_problem(Path::new("/Volumes/SSD/Torchsnap.app"), probe, never_asked);
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn translocated_copy_is_detected() {
        let bundle =
            Path::new("/private/var/folders/xy/abc/T/AppTranslocation/1234-ABCD/d/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, never_asked, never_asked),
            Some(LocationProblem::Translocated)
        );
    }

    #[test]
    fn a_folder_merely_named_like_volumes_is_fine() {
        let bundle = Path::new("/Users/someone/Volumes/Torchsnap.app");
        assert_eq!(
            install_location_problem(bundle, never_asked, never_asked),
            None
        );
    }

    #[test]
    fn a_path_that_is_no_app_bundle_cannot_update_itself() {
        for path in [
            "/Users/someone/torchsnap/target/debug",
            "/Applications/Torchsnap",
            "/Applications/Torchsnap.app/Contents/MacOS",
            "/Volumes/SSD/Torchsnap",
        ] {
            assert_eq!(
                install_location_problem(Path::new(path), never_asked, never_asked),
                Some(LocationProblem::NotInBundle),
                "{path}"
            );
        }
    }
}
