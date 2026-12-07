// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::filesystem::FsError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (Wit::Denied("a".into()), FsError::Denied("a".into())),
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

// =========================================================
// Readers
// =========================================================

fn reader_of(path: &str, bytes: &[u8]) -> FileReader {
    let fakes = crate::testing::fakes();
    fakes.put_file(path, bytes);
    open_read(path).expect("opens")
}

#[test]
fn a_reader_gives_its_size_its_time_and_any_range() {
    let fakes = crate::testing::fakes();
    fakes.put_file_modified("/tree/words", b"0123456789", 1_700_000_000_123);

    let reader = open_read("/tree/words").expect("opens");

    assert_eq!(reader.size_bytes(), 10);
    assert_eq!(reader.modified_unix_ms(), 1_700_000_000_123);
    assert_eq!(reader.read_at(2, 3).expect("reads"), b"234");
    assert_eq!(reader.read_at(8, 100).expect("reads"), b"89");
    assert_eq!(reader.read_at(10, 4).expect("reads"), b"");
    assert_eq!(reader.read_at(u64::MAX, 4).expect("reads"), b"");
}

#[test]
fn the_metadata_of_a_file_carries_the_time_a_test_gave_it() {
    let fakes = crate::testing::fakes();
    fakes.put_file_modified("/tree/words", b"abc", 42);

    assert_eq!(
        metadata("/tree/words").expect("measured").modified_unix_ms,
        42
    );
}

#[test]
fn a_reader_keeps_the_file_it_opened_when_the_path_gets_other_content() {
    let fakes = crate::testing::fakes();
    fakes.put_file("/tree/words", b"first");
    let reader = open_read("/tree/words").expect("opens");

    fakes.put_file("/tree/words", b"second version");

    assert_eq!(reader.size_bytes(), 5);
    assert_eq!(reader.read_at(0, 100).expect("reads"), b"first");
    assert_eq!(open_read("/tree/words").expect("opens").size_bytes(), 14);
}

#[test]
fn a_read_of_more_than_the_cap_is_refused_with_the_cap() {
    let reader = reader_of("/tree/words", b"abc");
    let cap = torchsnap_gadget_ui::limits::MAX_FILE_READ_BYTES;
    let most = u32::try_from(cap).expect("the cap fits a u32");

    assert_eq!(reader.read_at(0, most).expect("exactly the cap"), b"abc");
    assert_eq!(reader.read_at(0, most + 1), Err(FsError::TooLarge(cap)));
}

#[test]
fn a_file_longer_than_a_whole_read_may_be_opened() {
    let fakes = crate::testing::fakes();
    let cap = torchsnap_gadget_ui::limits::MAX_FILE_READ_BYTES;
    fakes.put_file(
        "/tree/big",
        &vec![0u8; usize::try_from(cap).expect("fits") + 1],
    );

    assert!(matches!(read("/tree/big"), Err(FsError::TooLarge(_))));
    assert_eq!(open_read("/tree/big").expect("opens").size_bytes(), cap + 1);
}

#[test]
fn opening_follows_the_rules_of_a_read() {
    let fakes = crate::testing::fakes();
    fakes.put_file("/tree/words", b"x");

    assert!(matches!(open_read("/tree/none"), Err(FsError::NotFound)));
    assert!(matches!(
        open_read("relative"),
        Err(FsError::InvalidPath(_))
    ));
    assert!(matches!(
        open_read("/tree/../words"),
        Err(FsError::InvalidPath(_))
    ));
}

#[test]
fn at_most_eight_readers_are_open_and_a_dropped_one_frees_its_place() {
    let fakes = crate::testing::fakes();
    fakes.put_file("/tree/words", b"x");

    let mut held: Vec<_> = (0..8)
        .map(|_| open_read("/tree/words").expect("a place is free"))
        .collect();
    let ninth = open_read("/tree/words");

    assert!(
        matches!(&ninth, Err(FsError::Other(text)) if text.contains("8 files")),
        "{:?}",
        ninth.err()
    );
    drop(held.pop());
    open_read("/tree/words").expect("the dropped reader's place is free");
}
