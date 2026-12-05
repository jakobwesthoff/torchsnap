// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
