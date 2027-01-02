// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const MAC: UpdateTarget = UpdateTarget::Mac {
    arch: Architecture::Aarch64,
};
const LINUX: UpdateTarget = UpdateTarget::Linux {
    arch: Architecture::X86_64,
    package: LinuxPackage::Tarball,
};

#[test]
fn the_mac_tries_the_app_key_before_the_plain_key() {
    assert_eq!(MAC.feed_keys(), ["darwin-aarch64-app", "darwin-aarch64"]);
}

#[test]
fn linux_reads_one_key_of_its_architecture() {
    assert_eq!(LINUX.feed_keys(), ["linux-x86_64"]);
}

#[test]
fn only_the_mac_installs() {
    assert!(MAC.installs());
    assert!(!LINUX.installs());
}

#[test]
fn the_current_target_matches_the_build_system() {
    let expected_mac = cfg!(target_os = "macos");
    assert_eq!(
        matches!(UpdateTarget::current(), UpdateTarget::Mac { .. }),
        expected_mac
    );
}
