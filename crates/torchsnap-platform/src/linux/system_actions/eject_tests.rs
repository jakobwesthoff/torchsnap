// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn the_optical_drive_is_the_first_sr_device() {
    let folder = tempfile::tempdir().expect("create a temp dir");
    for device in ["sda", "sr1", "sr0"] {
        fs::write(folder.path().join(device), "").expect("write a device");
    }
    assert_eq!(
        optical_drive(folder.path()),
        Some(PathBuf::from("/dev/sr0"))
    );
}

#[test]
fn a_computer_without_an_sr_device_has_no_optical_drive() {
    let folder = tempfile::tempdir().expect("create a temp dir");
    fs::write(folder.path().join("nvme0n1"), "").expect("write a device");
    assert_eq!(optical_drive(folder.path()), None);
    assert_eq!(optical_drive(&folder.path().join("missing")), None);
}

#[test]
fn ejecting_without_a_drive_says_so_and_runs_nothing() {
    let eject = Eject {
        program: PathBuf::from("/missing/eject"),
    };
    let error = eject
        .run("DiscDrive::eject", Path::new("/missing"))
        .expect_err("there is no drive");
    assert_eq!(
        error.into_cause().to_string(),
        "This computer has no optical drive"
    );
}

#[test]
fn the_drive_is_named_to_the_tool() {
    let eject = Eject {
        program: PathBuf::from("/usr/bin/eject"),
    };
    assert_eq!(
        program_and_arguments(&eject.command(Path::new("/dev/sr1"))),
        ("/usr/bin/eject".to_owned(), vec!["/dev/sr1".to_owned()])
    );
}
