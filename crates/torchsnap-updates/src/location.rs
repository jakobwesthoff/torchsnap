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
//! A bundle there is refused for its volume only when that is read-only,
//! so an app installed on an external drive can update itself. A read-only
//! volume that is a mounted disk image gets its own sentence, and any
//! other read-only volume, a network share for one, a neutral one.
//!
//! The update replaces the app in one atomic swap and nothing else. Two
//! more places cannot be updated: an app whose folder or bundle the user
//! may not change, and an app on a volume that cannot swap. Both get the
//! download.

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
    /// The user may not change the app's folder or the bundle itself.
    NotWritable,
    /// The app's volume cannot exchange two paths in one step.
    NoAtomicSwap,
    /// The client installs nothing on this system.
    NoInstaller,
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
            Self::NotWritable => {
                "Torchsnap cannot update itself because your account may not change the folder \
                 it is in. Download the new version instead."
            }
            Self::NoAtomicSwap => {
                "Torchsnap cannot update itself on this volume, which cannot replace an app in \
                 one step. Download the new version instead."
            }
            Self::NoInstaller => {
                "The Linux version of Torchsnap can't update itself yet. Download the new \
                 version from its release page and install it the way you installed this one."
            }
        }
    }
}

/// Why the bundle at `bundle` cannot replace itself, if it cannot.
/// `bundle` is the path `BundleSwap::locate` returned. The volume is asked
/// through `volume_is_read_only`, and only for a path under `/Volumes`.
/// `volume_is_disk_image` is asked only after that answered yes.
/// `bundle_is_writable` and `volume_can_swap` are asked for every bundle
/// the path and the read-only check let through, the second only once the
/// first said yes.
pub fn install_location_problem(
    bundle: &Path,
    volume_is_read_only: impl FnOnce() -> bool,
    volume_is_disk_image: impl FnOnce() -> bool,
    bundle_is_writable: impl FnOnce() -> bool,
    volume_can_swap: impl FnOnce() -> bool,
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
    // from asking the system about a read-only volume. A second drive is
    // mounted under /Volumes too, and an app there is judged by the same
    // rights and swap checks below.
    if bundle.starts_with("/Volumes") && volume_is_read_only() {
        return Some(if volume_is_disk_image() {
            LocationProblem::DiskImage
        } else {
            LocationProblem::ReadOnlyVolume
        });
    }
    if !bundle_is_writable() {
        return Some(LocationProblem::NotWritable);
    }
    if !volume_can_swap() {
        return Some(LocationProblem::NoAtomicSwap);
    }
    None
}

#[cfg(test)]
#[path = "location_tests.rs"]
mod tests;
