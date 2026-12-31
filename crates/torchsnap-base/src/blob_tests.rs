// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;
use std::sync::Mutex;
use std::time::Duration;

use super::*;

fn bounds() -> ReadBounds {
    ReadBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        abort: None,
    }
}

#[test]
fn a_memory_blob_reads_up_to_the_bytes_asked_for_and_stops_at_its_end() {
    let blob = MemoryBlob::new(b"0123456789".to_vec());

    for (offset, max_bytes, expected) in [
        (0, 4, "0123"),
        (3, 4, "3456"),
        (8, 4, "89"),
        (10, 4, ""),
        (11, 4, ""),
        (u64::MAX, 4, ""),
        (0, usize::MAX, "0123456789"),
        (2, 0, ""),
    ] {
        let read = blob
            .read_at(offset, max_bytes, &bounds())
            .expect("memory reads");
        assert_eq!(read, expected.as_bytes(), "{max_bytes} from {offset}");
    }
}

#[test]
fn a_memory_blob_holds_its_bytes() {
    let blob = MemoryBlob::new(vec![0; 5]);

    assert_eq!((blob.size_bytes(), blob.held_bytes()), (5, 5));
}

/// A blob of `size` bytes, each the low byte of its offset, whose read
/// number `fails_at` answers with `failure`.
struct Pieces {
    size: u64,
    fails: Option<(usize, fn() -> BlobError)>,
    asked: Mutex<Vec<(u64, usize)>>,
}

impl Blob for Pieces {
    fn size_bytes(&self) -> u64 {
        self.size
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(
        &self,
        offset: u64,
        max_bytes: usize,
        _bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError> {
        let mut asked = self.asked.lock().expect("no test thread panicked");
        asked.push((offset, max_bytes));
        if let Some((at, failure)) = self.fails
            && at == asked.len()
        {
            return Err(failure());
        }
        let end = self.size.min(offset.saturating_add(max_bytes as u64));
        Ok((offset..end).map(|at| at as u8).collect())
    }
}

fn pieces(size: u64, fails: Option<(usize, fn() -> BlobError)>) -> Pieces {
    Pieces {
        size,
        fails,
        asked: Mutex::default(),
    }
}

#[test]
fn read_all_joins_the_pieces() {
    let size = 2 * PIECE_BYTES as u64 + 3;
    let blob = pieces(size, None);

    let content = read_all(&blob, &bounds()).expect("every read answers");

    assert_eq!(content.len() as u64, size);
    assert!(
        content
            .iter()
            .enumerate()
            .all(|(at, byte)| *byte == at as u8)
    );
    let asked = blob.asked.lock().expect("no test thread panicked");
    assert_eq!(asked.len(), 3);
}

#[test]
fn read_all_reserves_the_size_of_the_blob() {
    let content = read_all(&pieces(3, None), &bounds()).expect("every read answers");

    assert_eq!(content.capacity(), 3);
}

#[test]
fn read_all_of_an_empty_blob_is_empty() {
    let content = read_all(&pieces(0, None), &bounds()).expect("nothing to read");

    assert!(content.is_empty());
}

#[test]
fn read_all_passes_a_failed_read_on() {
    let gone = read_all(
        &pieces(3 * PIECE_BYTES as u64, Some((2, || BlobError::Gone))),
        &bounds(),
    );
    let stopped = read_all(
        &pieces(3 * PIECE_BYTES as u64, Some((1, || BlobError::Stopped))),
        &bounds(),
    );

    assert!(matches!(gone, Err(BlobError::Gone)), "{gone:?}");
    assert!(matches!(stopped, Err(BlobError::Stopped)), "{stopped:?}");
}

#[test]
fn read_all_fails_when_a_blob_ends_before_its_size() {
    struct Short;
    impl Blob for Short {
        fn size_bytes(&self) -> u64 {
            4
        }
        fn held_bytes(&self) -> u64 {
            0
        }
        fn read_at(&self, _: u64, _: usize, _: &ReadBounds) -> Result<Vec<u8>, BlobError> {
            Ok(Vec::new())
        }
    }

    let read = read_all(&Short, &bounds());

    assert!(matches!(read, Err(BlobError::Failed(_))), "{read:?}");
}

#[test]
fn a_blob_reader_reads_and_seeks_as_a_cursor_does() {
    let bytes: Vec<u8> = (0..=99).collect();
    let blob = MemoryBlob::new(bytes.clone());
    let failure = OnceLock::new();
    let mut reader = BlobReader::new(&blob, &bounds, &failure);
    let mut cursor = Cursor::new(bytes);

    for seek in [
        SeekFrom::Start(0),
        SeekFrom::Start(90),
        SeekFrom::End(-5),
        SeekFrom::Current(-20),
        SeekFrom::End(10),
        SeekFrom::Start(3),
    ] {
        assert_eq!(
            reader.seek(seek).expect("seeks"),
            cursor.seek(seek).expect("seeks")
        );
        let (mut read, mut expected) = ([0_u8; 8], [0_u8; 8]);
        let count = reader.read(&mut read).expect("reads");
        assert_eq!(
            count,
            cursor.read(&mut expected).expect("reads"),
            "{seek:?}"
        );
        assert_eq!(read, expected, "{seek:?}");
    }
    reader
        .seek(SeekFrom::Current(-1000))
        .expect_err("no position before the start");
    assert!(failure.get().is_none());
}

#[test]
fn a_blob_reader_can_end_the_content_early() {
    let blob = MemoryBlob::new(b"picture and the rest".to_vec());
    let failure = OnceLock::new();
    let mut reader = BlobReader::new(&blob, &bounds, &failure).ending_at(7);
    let mut read = Vec::new();

    reader.read_to_end(&mut read).expect("reads");

    assert_eq!(read, b"picture");
    assert_eq!(reader.seek(SeekFrom::End(0)).expect("seeks"), 7);
}

struct StoppedBlob;

impl Blob for StoppedBlob {
    fn size_bytes(&self) -> u64 {
        4
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, _: u64, _: usize, _: &ReadBounds) -> Result<Vec<u8>, BlobError> {
        Err(BlobError::Stopped)
    }
}

#[test]
fn a_blob_reader_keeps_why_a_read_failed() {
    let failure = OnceLock::new();
    let mut reader = BlobReader::new(&StoppedBlob, &bounds, &failure);

    reader.read(&mut [0; 4]).expect_err("the read fails");

    assert!(matches!(failure.get(), Some(BlobError::Stopped)));
}

/// So one read of a blob never asks it for more than it may be asked for.
#[test]
fn a_reader_asks_for_at_most_one_piece() {
    let blob = MemoryBlob::new(vec![0; PIECE_BYTES + 1]);
    let failure = OnceLock::new();
    let mut reader = BlobReader::new(&blob, &bounds, &failure);

    let read = reader.read(&mut vec![0; PIECE_BYTES + 1]).expect("reads");

    assert_eq!(read, PIECE_BYTES);
}
