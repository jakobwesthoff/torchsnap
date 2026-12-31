// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::io::{BufRead, ErrorKind, Read, Seek, SeekFrom};
use std::rc::Rc;

use super::*;
use crate::testing::host::blobs as fake;
use crate::torchsnap::host::blobs::BlobError as Wit;

/// More than the reader takes from the host at a time, each byte telling
/// where it is.
fn long_content() -> Vec<u8> {
    (0..3 * 1024 * 1024 + 7)
        .map(|at| (at % 251) as u8)
        .collect()
}

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (Wit::Gone, BlobError::Gone),
        (Wit::TooLarge(7), BlobError::TooLarge(7)),
        (Wit::Other("a".into()), BlobError::Other("a".into())),
    ];
    for (wit, expected) in cases {
        assert_eq!(BlobError::from(wit), expected);
    }
}

// The cases of the host's own tests of `read-at`.
#[test]
fn a_read_gives_up_to_the_bytes_asked_for_and_stops_at_the_end() {
    let blob = Blob::from_bytes(b"0123456789");

    assert_eq!(blob.size_bytes(), 10);
    for (offset, max_bytes, expected) in [
        (0, 4, "0123"),
        (3, 4, "3456"),
        (8, 4, "89"),
        (10, 4, ""),
        (11, 4, ""),
        (u64::MAX, 4, ""),
    ] {
        let read = blob.read_at(offset, max_bytes).expect("reads");
        assert_eq!(read, expected.as_bytes(), "{max_bytes} from {offset}");
    }
}

#[test]
fn a_read_of_more_than_the_limit_is_refused_with_the_limit() {
    let blob = Blob::from_bytes(b"abc");
    let limit = torchsnap_gadget_ui::limits::MAX_READ_BYTES;
    let most = u32::try_from(limit).expect("the limit fits a u32");

    assert_eq!(blob.read_at(0, most).expect("exactly the limit"), b"abc");
    assert_eq!(blob.read_at(0, most + 1), Err(BlobError::TooLarge(limit)));
}

#[test]
fn a_reader_reads_the_whole_content_in_reads_of_any_size() {
    let content = long_content();
    let blob = Blob::from_bytes(&content);

    let mut whole = Vec::new();
    blob.reader().read_to_end(&mut whole).expect("reads");
    let mut in_small_reads = Vec::new();
    let mut reader = blob.reader();
    let mut buffer = [0; 4093];
    loop {
        let read = reader.read(&mut buffer).expect("reads");
        if read == 0 {
            break;
        }
        in_small_reads.extend_from_slice(&buffer[..read]);
    }

    assert!(whole == content);
    assert!(in_small_reads == content);
}

#[test]
fn a_reader_asks_the_host_for_a_mebibyte_at_a_time() {
    struct Counted(Vec<u8>, Rc<Cell<usize>>);
    impl fake::Content for Counted {
        fn size_bytes(&self) -> u64 {
            self.0.len() as u64
        }
        fn read_at(&self, offset: u64, max_bytes: usize) -> Result<Vec<u8>, Wit> {
            self.1.set(self.1.get() + 1);
            fake::Content::read_at(&self.0, offset, max_bytes)
        }
    }
    let content = long_content();
    let reads = Rc::new(Cell::new(0));
    let blob = Blob {
        inner: fake::Blob::shared(Rc::new(Counted(content.clone(), Rc::clone(&reads)))),
    };

    let mut reader = blob.reader();
    let mut whole = vec![0; content.len()];
    for part in whole.chunks_mut(4093) {
        reader.read_exact(part).expect("reads");
    }

    assert!(whole == content);
    assert_eq!(reads.get(), 4);
}

#[test]
fn a_reader_reads_lines_without_a_buffer_around_it() {
    let blob = Blob::from_bytes(b"first\nsecond\n");

    let lines: std::io::Result<Vec<String>> = blob.reader().lines().collect();

    assert_eq!(lines.expect("reads"), ["first", "second"]);
}

#[test]
fn a_reader_seeks_from_the_start_the_end_and_its_position() {
    let content = long_content();
    let length = content.len() as u64;
    let blob = Blob::from_bytes(&content);
    let mut reader = blob.reader();
    let mut four = [0; 4];
    let mut expect_at = |reader: &mut BlobReader<'_>, at: usize| {
        reader.read_exact(&mut four).expect("reads");
        assert_eq!(four[..], content[at..at + 4], "at {at}");
    };

    assert_eq!(
        reader.seek(SeekFrom::Start(2_000_000)).expect("seeks"),
        2_000_000
    );
    expect_at(&mut reader, 2_000_000);
    assert_eq!(
        reader.seek(SeekFrom::Current(-6)).expect("seeks"),
        1_999_998
    );
    expect_at(&mut reader, 1_999_998);
    assert_eq!(reader.seek(SeekFrom::End(-4)).expect("seeks"), length - 4);
    expect_at(&mut reader, content.len() - 4);
    assert_eq!(reader.seek(SeekFrom::Start(1)).expect("seeks"), 1);
    expect_at(&mut reader, 1);
}

#[test]
fn a_seek_before_the_start_fails_and_one_past_the_end_reads_nothing() {
    let blob = Blob::from_bytes(b"0123456789");
    let mut reader = blob.reader();
    reader.seek(SeekFrom::Start(3)).expect("seeks");

    for before in [SeekFrom::Current(-4), SeekFrom::End(-11)] {
        let error = reader.seek(before).expect_err("before the start");
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "{before:?}");
    }
    assert_eq!(reader.stream_position().expect("asks"), 3, "unmoved");
    assert_eq!(reader.seek(SeekFrom::End(5)).expect("seeks"), 15);
    assert_eq!(reader.read(&mut [0; 4]).expect("reads"), 0);
}

#[test]
fn a_reader_passes_a_failed_read_on_with_its_reason() {
    struct Deleted;
    impl fake::Content for Deleted {
        fn size_bytes(&self) -> u64 {
            4
        }
        fn read_at(&self, _: u64, _: usize) -> Result<Vec<u8>, Wit> {
            Err(Wit::Gone)
        }
    }
    let blob = Blob {
        inner: fake::Blob::shared(Rc::new(Deleted)),
    };

    let error = blob
        .reader()
        .read(&mut [0; 4])
        .expect_err("the content is gone");

    let reason = error.get_ref().and_then(|e| e.downcast_ref::<BlobError>());
    assert_eq!(reason, Some(&BlobError::Gone), "{error}");
}
