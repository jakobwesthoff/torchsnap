// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The operating system and the CPU architecture the host runs on.

use crate::torchsnap::host::platform as wit;

/// The host's operating system.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Os {
    Macos,
    Linux,
    Windows,
    /// Another system, by the name the host gives it.
    Other(String),
}

/// The host's CPU architecture.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
    /// Another architecture, by the name the host gives it.
    Other(String),
}

impl From<wit::Os> for Os {
    fn from(os: wit::Os) -> Self {
        match os {
            wit::Os::Macos => Self::Macos,
            wit::Os::Linux => Self::Linux,
            wit::Os::Windows => Self::Windows,
            wit::Os::Other(name) => Self::Other(name),
        }
    }
}

impl From<Os> for wit::Os {
    fn from(os: Os) -> Self {
        match os {
            Os::Macos => Self::Macos,
            Os::Linux => Self::Linux,
            Os::Windows => Self::Windows,
            Os::Other(name) => Self::Other(name),
        }
    }
}

impl From<wit::Arch> for Arch {
    fn from(arch: wit::Arch) -> Self {
        match arch {
            wit::Arch::X8664 => Self::X86_64,
            wit::Arch::Aarch64 => Self::Aarch64,
            wit::Arch::Other(name) => Self::Other(name),
        }
    }
}

impl From<Arch> for wit::Arch {
    fn from(arch: Arch) -> Self {
        match arch {
            Arch::X86_64 => Self::X8664,
            Arch::Aarch64 => Self::Aarch64,
            Arch::Other(name) => Self::Other(name),
        }
    }
}

/// The host's operating system.
pub fn current_os() -> Os {
    crate::imports::platform::current_os().into()
}

/// The host's CPU architecture.
pub fn current_arch() -> Arch {
    crate::imports::platform::current_arch().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torchsnap::host::platform as wit;

    #[test]
    fn the_host_values_arrive_as_the_sdks() {
        assert_eq!(Os::from(wit::Os::Macos), Os::Macos);
        assert_eq!(Os::from(wit::Os::Linux), Os::Linux);
        assert_eq!(Os::from(wit::Os::Windows), Os::Windows);
        assert_eq!(
            Os::from(wit::Os::Other("beos".into())),
            Os::Other("beos".into())
        );
        assert_eq!(Arch::from(wit::Arch::X8664), Arch::X86_64);
        assert_eq!(Arch::from(wit::Arch::Aarch64), Arch::Aarch64);
        assert_eq!(
            Arch::from(wit::Arch::Other("mips".into())),
            Arch::Other("mips".into())
        );
    }

    #[test]
    fn the_sdks_values_go_back_to_the_host_ones() {
        assert!(matches!(wit::Os::from(Os::Linux), wit::Os::Linux));
        assert!(matches!(wit::Arch::from(Arch::X86_64), wit::Arch::X8664));
    }

    #[test]
    fn the_calls_read_the_fakes() {
        let fakes = crate::testing::fakes();
        assert_eq!(current_os(), Os::Macos);
        assert_eq!(current_arch(), Arch::Aarch64);
        fakes.set_platform(Os::Linux, Arch::X86_64);
        assert_eq!(current_os(), Os::Linux);
        assert_eq!(current_arch(), Arch::X86_64);
    }
}
