// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::filesystem::FsError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (
            Wit::PermissionDenied("a".into()),
            FsError::PermissionDenied("a".into()),
        ),
        (
            Wit::InvalidPath("b".into()),
            FsError::InvalidPath("b".into()),
        ),
        (Wit::NotFound, FsError::NotFound),
        (Wit::NotDownloaded, FsError::NotDownloaded),
        (Wit::TooLarge(7), FsError::TooLarge(7)),
        (Wit::NotAFile, FsError::NotAFile),
        (Wit::Io("c".into()), FsError::Io("c".into())),
        (Wit::Other("d".into()), FsError::Other("d".into())),
    ];
    for (wit, expected) in cases {
        assert_eq!(FsError::from(wit), expected);
    }
}

#[test]
fn a_file_that_is_not_downloaded_tells_the_gadget_what_to_do() {
    let text = FsError::NotDownloaded.to_string();
    assert!(text.contains("iCloud"), "{text}");
    assert!(text.contains("task of the gadget"), "{text}");
    assert!(text.contains("to_gadget"), "{text}");
}

#[test]
fn the_other_errors_name_their_case() {
    assert_eq!(
        FsError::TooLarge(16).to_string(),
        "the file is longer than the 16-byte read limit"
    );
    assert_eq!(FsError::NotAFile.to_string(), "not a regular file");
    assert_eq!(FsError::NotFound.to_string(), "not found");
}

#[test]
fn the_calls_reach_the_fakes_and_the_metadata_is_the_sdks() {
    let fakes = crate::testing::fakes();
    fakes.put_file("/tree/a", b"abc");
    assert_eq!(read("/tree/a").expect("reads"), b"abc");
    assert!(exists("/tree/a"));
    let metadata = metadata("/tree/a").expect("measured");
    assert_eq!(metadata.size_bytes, 3);
    assert!(!metadata.is_symlink);
    assert!(matches!(read("/tree/none"), Err(FsError::NotFound)));
}
