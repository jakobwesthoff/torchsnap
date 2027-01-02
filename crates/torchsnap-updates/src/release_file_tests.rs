// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use super::*;

const RELEASE: &str = "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.18.0-beta.1";

fn address(target: UpdateTarget) -> String {
    download_url(target, &Version::parse("0.18.0-beta.1").expect("a version"))
}

fn linux(arch: Architecture, package: LinuxPackage) -> UpdateTarget {
    UpdateTarget::Linux { arch, package }
}

#[test]
fn the_mac_downloads_the_disk_image_of_the_offered_version() {
    let mac = UpdateTarget::Mac {
        arch: Architecture::Aarch64,
    };
    assert_eq!(address(mac), format!("{RELEASE}/Torchsnap.dmg"));
}

#[test]
fn an_appimage_downloads_the_appimage_of_its_architecture() {
    for (arch, name) in [
        (Architecture::Aarch64, "Torchsnap-aarch64.AppImage"),
        (Architecture::X86_64, "Torchsnap-x86_64.AppImage"),
    ] {
        assert_eq!(
            address(linux(arch, LinuxPackage::AppImage)),
            format!("{RELEASE}/{name}")
        );
    }
}

#[test]
fn a_tarball_install_downloads_the_tarball_of_its_architecture() {
    for (arch, name) in [
        (Architecture::Aarch64, "Torchsnap-aarch64.tar.gz"),
        (Architecture::X86_64, "Torchsnap-x86_64.tar.gz"),
    ] {
        assert_eq!(
            address(linux(arch, LinuxPackage::Tarball)),
            format!("{RELEASE}/{name}")
        );
    }
}

#[test]
fn an_executable_below_appdir_is_the_appimage() {
    let package = LinuxPackage::of(
        Path::new("/tmp/.mount_TorchsA1/usr/bin/torchsnap"),
        Some(Path::new("/tmp/.mount_TorchsA1")),
    );
    assert_eq!(package, LinuxPackage::AppImage);
}

#[test]
fn appdir_of_another_image_leaves_a_tarball_install_one() {
    let package = LinuxPackage::of(
        Path::new("/home/ada/.local/bin/torchsnap"),
        Some(Path::new("/tmp/.mount_EditorB2")),
    );
    assert_eq!(package, LinuxPackage::Tarball);
}

#[test]
fn a_directory_that_only_shares_a_prefix_of_the_name_does_not_hold_the_executable() {
    let package = LinuxPackage::of(
        Path::new("/tmp/.mount_TorchsA12/usr/bin/torchsnap"),
        Some(Path::new("/tmp/.mount_TorchsA1")),
    );
    assert_eq!(package, LinuxPackage::Tarball);
}

#[test]
fn without_appdir_the_install_is_a_tarball() {
    let executable = Path::new("/usr/local/bin/torchsnap");
    assert_eq!(LinuxPackage::of(executable, None), LinuxPackage::Tarball);
    assert_eq!(
        LinuxPackage::of(executable, Some(Path::new(""))),
        LinuxPackage::Tarball
    );
}
