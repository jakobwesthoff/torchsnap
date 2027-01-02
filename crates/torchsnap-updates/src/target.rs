// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the update client differs in per system.
//!
//! The target is built once from the system the build runs on. The feed,
//! the engine and the state machine ask it instead of testing the system
//! themselves.

use super::release_file::LinuxPackage;

// A build for another architecture would have no release to update to.
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
compile_error!("Torchsnap publishes releases for aarch64 and x86_64 only");

/// A CPU architecture that releases are published for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Architecture {
    Aarch64,
    X86_64,
}

impl Architecture {
    #[cfg(target_arch = "aarch64")]
    const CURRENT: Self = Self::Aarch64;
    #[cfg(target_arch = "x86_64")]
    const CURRENT: Self = Self::X86_64;

    /// The name in the feed's keys and in the names of the release files.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Aarch64 => "aarch64",
            Self::X86_64 => "x86_64",
        }
    }
}

/// The system the update client runs on, with its CPU architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTarget {
    /// Installs the `.app` from the feed's `darwin-<arch>-app` or
    /// `darwin-<arch>` entry and honours the feed's `min_macos`.
    Mac { arch: Architecture },
    /// Installs nothing. It reads the feed's `linux-<arch>` entry only to
    /// learn that a version exists.
    Linux {
        arch: Architecture,
        package: LinuxPackage,
    },
}

impl UpdateTarget {
    /// The system this build runs on. A system without an update client
    /// of its own counts as Linux: it never installs either.
    pub fn current() -> Self {
        let arch = Architecture::CURRENT;
        if cfg!(target_os = "macos") {
            Self::Mac { arch }
        } else {
            Self::Linux {
                arch,
                package: LinuxPackage::running(),
            }
        }
    }

    /// The feed keys, in the order they are tried.
    pub(crate) fn feed_keys(self) -> Vec<String> {
        match self {
            Self::Mac { arch } => {
                let arch = arch.name();
                vec![format!("darwin-{arch}-app"), format!("darwin-{arch}")]
            }
            Self::Linux { arch, .. } => vec![format!("linux-{}", arch.name())],
        }
    }

    /// Whether the client replaces the running copy itself.
    pub(crate) fn installs(self) -> bool {
        matches!(self, Self::Mac { .. })
    }
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
