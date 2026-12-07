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
