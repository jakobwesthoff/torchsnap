// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::updates::testkit::bundle_archive;

#[test]
fn extracting_reports_that_unix_file_modes_are_missing() {
    let scratch = tempfile::tempdir().unwrap();
    let staging = scratch.path().join("staging");
    fs::create_dir(&staging).unwrap();

    let error = extract(&bundle_archive("0.17.0"), &staging, "0.17.0")
        .expect_err("no file can be given its mode");

    let ExtractError::Io(io) = &error else {
        panic!("expected an io error, got {error:?}");
    };
    assert_eq!(io.kind(), io::ErrorKind::Unsupported);
    assert_eq!(io.to_string(), modes::UNSUPPORTED);
}
