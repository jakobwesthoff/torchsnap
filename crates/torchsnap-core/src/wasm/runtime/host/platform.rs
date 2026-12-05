// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Platform host import
//
// Stateless. Returns the host's OS and CPU architecture via
// `cfg!()` macros at compile time. No permission gate, no
// setters — the values are informational and don't widen
// the sandbox.
// =========================================================

use crate::wasm::bindings;

use super::super::GadgetState;

impl bindings::torchsnap::host::platform::Host for GadgetState {
    fn current_os(&mut self) -> bindings::torchsnap::host::platform::Os {
        use bindings::torchsnap::host::platform::Os;

        if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(target_os = "linux") {
            Os::Linux
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Other(std::env::consts::OS.to_string())
        }
    }

    fn current_arch(&mut self) -> bindings::torchsnap::host::platform::Arch {
        use bindings::torchsnap::host::platform::Arch;

        if cfg!(target_arch = "x86_64") {
            Arch::X8664
        } else if cfg!(target_arch = "aarch64") {
            Arch::Aarch64
        } else {
            Arch::Other(std::env::consts::ARCH.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bindings::torchsnap::host::platform::{Arch, Host, Os};

    #[test]
    fn the_os_is_the_one_the_host_was_built_for() {
        let os = GadgetState::default_for_test().current_os();

        match std::env::consts::OS {
            "macos" => assert!(matches!(os, Os::Macos), "{os:?}"),
            "linux" => assert!(matches!(os, Os::Linux), "{os:?}"),
            "windows" => assert!(matches!(os, Os::Windows), "{os:?}"),
            other => assert!(matches!(&os, Os::Other(name) if name == other), "{os:?}"),
        }
    }

    #[test]
    fn the_arch_is_the_one_the_host_was_built_for() {
        let arch = GadgetState::default_for_test().current_arch();

        match std::env::consts::ARCH {
            "x86_64" => assert!(matches!(arch, Arch::X8664), "{arch:?}"),
            "aarch64" => assert!(matches!(arch, Arch::Aarch64), "{arch:?}"),
            other => assert!(
                matches!(&arch, Arch::Other(name) if name == other),
                "{arch:?}"
            ),
        }
    }
}
