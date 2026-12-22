// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::write::GzEncoder;

use super::*;

fn gzip(text: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(text).expect("the encoder takes the text");
    encoder.finish().expect("the encoder finishes")
}

fn read_all(mut reader: Box<dyn Read>) -> io::Result<Vec<u8>> {
    let mut text = Vec::new();
    reader.read_to_end(&mut text)?;
    Ok(text)
}

#[test]
fn passes_plain_text_through() {
    let text = "Käse :: cheese\n".as_bytes().to_vec();
    assert_eq!(read_all(open(text.clone())).expect("reads"), text);
}

#[test]
fn decodes_gzip_by_its_magic_bytes() {
    let text = "Käse :: cheese\n".repeat(1000).into_bytes();
    assert_eq!(read_all(open(gzip(&text))).expect("reads"), text);
}

#[test]
fn decodes_several_gzip_members_as_one_text() {
    let mut archive = gzip(b"eins\n");
    archive.extend(gzip(b"zwei\n"));
    assert_eq!(read_all(open(archive)).expect("reads"), b"eins\nzwei\n");
}

#[test]
fn empty_input_is_an_empty_text() {
    assert_eq!(read_all(open(Vec::new())).expect("reads"), b"");
}

#[test]
fn a_single_byte_is_plain_text() {
    assert_eq!(read_all(open(vec![0x1f])).expect("reads"), [0x1f]);
}

#[test]
fn text_of_exactly_the_cap_passes() {
    let text = vec![b'a'; 1000];
    assert_eq!(
        read_all(open_capped(text.clone(), 1000)).expect("reads"),
        text
    );
}

#[test]
fn plain_text_one_byte_over_the_cap_fails() {
    let error = read_all(open_capped(vec![b'a'; 1001], 1000)).expect_err("too long");
    assert!(is_too_large(&error), "{error}");
}

#[test]
fn a_small_archive_that_expands_past_the_cap_fails() {
    let bomb = gzip(&vec![b'a'; 1_000_000]);
    assert!(bomb.len() < 10_000, "the archive is small: {}", bomb.len());
    let error = read_all(open_capped(bomb, 100_000)).expect_err("too long");
    assert!(is_too_large(&error), "{error}");
}

#[test]
fn a_truncated_archive_fails_without_being_too_large() {
    let mut archive = gzip(&"text\n".repeat(10_000).into_bytes());
    archive.truncate(archive.len() / 2);
    let error = read_all(open(archive)).expect_err("truncated");
    assert!(!is_too_large(&error), "{error}");
}

#[test]
fn a_corrupt_archive_fails_without_being_too_large() {
    let mut archive = gzip(&"text\n".repeat(10_000).into_bytes());
    let middle = archive.len() / 2;
    archive[middle] ^= 0xff;
    let error = read_all(open(archive)).expect_err("corrupt");
    assert!(!is_too_large(&error), "{error}");
}

#[test]
fn another_io_error_is_not_too_large() {
    assert!(!is_too_large(&io::Error::other("something else")));
}

#[test]
fn a_reader_of_plain_text_is_passed_through() {
    let text = "Käse :: cheese\n".repeat(100).into_bytes();
    let reader = open_reader(Cursor::new(text.clone())).expect("opens");
    assert_eq!(read_all(reader).expect("reads"), text);
}

#[test]
fn a_reader_of_gzip_is_decoded() {
    let text = "Käse :: cheese\n".repeat(5000).into_bytes();
    let reader = open_reader(Cursor::new(gzip(&text))).expect("opens");
    assert_eq!(read_all(reader).expect("reads"), text);
}

/// Gives one byte at a time, as a slow source may.
struct Dripping(Cursor<Vec<u8>>);

impl Read for Dripping {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let wanted = 1.min(buffer.len());
        self.0.read(&mut buffer[..wanted])
    }
}

#[test]
fn a_reader_that_gives_a_byte_at_a_time_is_still_decoded() {
    let text = "a line\n".repeat(200).into_bytes();
    let reader = open_reader(Dripping(Cursor::new(gzip(&text)))).expect("opens");
    assert_eq!(read_all(reader).expect("reads"), text);
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the disk went away"))
    }
}

#[test]
fn a_reader_that_fails_at_the_first_read_fails_to_open() {
    assert!(open_reader(Failing).is_err());
}

#[test]
fn a_reader_of_an_over_long_text_fails_too_large() {
    let reader = open_reader_capped(Cursor::new(vec![b'a'; 1001]), 1000).expect("opens");
    let error = read_all(reader).expect_err("too long");
    assert!(is_too_large(&error), "{error}");
}
