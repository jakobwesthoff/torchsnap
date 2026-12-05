// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the running copy of Torchsnap can replace itself.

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
