// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Read;

use torchsnap_gadget_sdk::testing;

use super::*;

fn with_file(path: &str, bytes: &[u8]) {
    testing::fakes().put_file(path, bytes);
}

#[test]
fn reads_a_file_in_the_parts_the_caller_asks_for() {
    let text: Vec<u8> = (0..200_000_u32).map(|n| (n % 251) as u8).collect();
    with_file("/data/files/data-file", &text);
    let mut source = FileSource::open("/data/files/data-file").expect("opens");
    assert_eq!(source.size_bytes(), text.len() as u64);
    let mut read = Vec::new();
    let mut buffer = vec![0_u8; 4096];
    loop {
        let count = source.read(&mut buffer).expect("reads");
        if count == 0 {
            break;
        }
        read.extend_from_slice(&buffer[..count]);
    }
    assert_eq!(read, text);
}

#[test]
fn a_file_longer_than_one_read_ahead_arrives_whole() {
    let text = vec![b'x'; (READ_AHEAD as usize) * 2 + 17];
    with_file("/data/files/data-file", &text);
    let mut source = FileSource::open("/data/files/data-file").expect("opens");
    let mut read = Vec::new();
    source.read_to_end(&mut read).expect("reads");
    assert_eq!(read.len(), text.len());
}

#[test]
fn an_empty_file_reads_nothing() {
    with_file("/data/files/data-file", b"");
    let mut source = FileSource::open("/data/files/data-file").expect("opens");
    let mut read = Vec::new();
    assert_eq!(source.read_to_end(&mut read).expect("reads"), 0);
}

#[test]
fn a_missing_file_does_not_open() {
    testing::fakes();
    assert!(matches!(
        FileSource::open("/data/files/missing"),
        Err(FsError::NotFound)
    ));
}
