// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the update client differs in per system.
//!
//! The target is built once from the system the build runs on. The feed,
//! the engine and the state machine ask it instead of testing the system
//! themselves.

use semver::Version;

/// The system the update client runs on, with its CPU architecture
/// (`aarch64`, `x86_64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTarget {
    /// Installs the `.app` from the feed's `darwin-<arch>-app` or
    /// `darwin-<arch>` entry and honours the feed's `min_macos`.
    Mac { arch: &'static str },
    /// Installs nothing. It reads the feed's `linux-<arch>` entry only to
    /// learn that a version exists and links to that version's release
    /// page.
    Linux { arch: &'static str },
}

impl UpdateTarget {
    /// The system this build runs on. A system without an update client
    /// of its own counts as Linux: it never installs either.
    pub fn current() -> Self {
        let arch = std::env::consts::ARCH;
        if cfg!(target_os = "macos") {
            Self::Mac { arch }
        } else {
            Self::Linux { arch }
        }
    }

    /// The feed keys, in the order they are tried.
    pub(crate) fn feed_keys(self) -> Vec<String> {
        match self {
            Self::Mac { arch } => vec![format!("darwin-{arch}-app"), format!("darwin-{arch}")],
            Self::Linux { arch } => vec![format!("linux-{arch}")],
        }
    }

    /// Whether the client replaces the running copy itself.
    pub(crate) fn installs(self) -> bool {
        matches!(self, Self::Mac { .. })
    }

    /// Where "Download" goes for `version`.
    pub fn download_url(self, version: &Version) -> String {
        match self {
            Self::Mac { .. } => {
                "https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg"
                    .to_string()
            }
            Self::Linux { .. } => {
                format!("https://github.com/jakobwesthoff/torchsnap/releases/tag/v{version}")
            }
        }
    }
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
