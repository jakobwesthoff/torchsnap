// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const MAC: UpdateTarget = UpdateTarget::Mac { arch: "aarch64" };
const LINUX: UpdateTarget = UpdateTarget::Linux { arch: "x86_64" };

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
fn the_mac_downloads_the_latest_disk_image() {
    assert_eq!(
        MAC.download_url(&Version::new(0, 18, 0)),
        "https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg"
    );
}

#[test]
fn linux_downloads_from_the_release_page_of_the_version() {
    assert_eq!(
        LINUX.download_url(&Version::parse("0.18.0-beta.1").unwrap()),
        "https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.18.0-beta.1"
    );
}

#[test]
fn the_current_target_matches_the_build_system() {
    let expected_mac = cfg!(target_os = "macos");
    assert_eq!(
        matches!(UpdateTarget::current(), UpdateTarget::Mac { .. }),
        expected_mac
    );
}
