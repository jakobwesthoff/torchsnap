// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn marker_is_consumed_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    assert!(!take(dir.path()));
    write(dir.path()).unwrap();
    assert!(take(dir.path()));
    assert!(!take(dir.path()));
}

#[test]
fn write_creates_the_data_directory() {
    let dir = tempfile::tempdir().expect("temp dir");
    let nested = dir.path().join("not-yet-there");
    write(&nested).unwrap();
    assert!(take(&nested));
}

#[test]
fn marker_keeps_the_name_releases_up_to_0_16_use() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(dir.path()).unwrap();
    assert!(dir.path().join(".show-launcher-after-update").is_file());
}

#[test]
fn a_marker_that_cannot_be_removed_counts_as_absent() {
    // A directory of that name makes `remove_file` fail with
    // something other than NotFound.
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(dir.path().join(MARKER_FILE)).unwrap();
    assert!(!take(dir.path()));
}
