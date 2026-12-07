// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests on the real word list. They read the path in the environment
//! variable `TORCHSNAP_DING_FILE` and are ignored without `--ignored`.

use std::io::Read;

use crate::parser::{Header, LineSplitter, parse_line};
use crate::rows::terms_of;
use crate::source;

#[test]
#[ignore = "needs TORCHSNAP_DING_FILE"]
fn the_real_file_parses_as_its_header_promises() {
    let path = std::env::var("TORCHSNAP_DING_FILE").expect("TORCHSNAP_DING_FILE names the file");
    let mut reader = source::open(std::fs::read(path).expect("the file reads"));
    let mut splitter = LineSplitter::new();
    let mut header = Header::default();
    let (mut lines, mut parts, mut malformed, mut abbreviations, mut alternatives) =
        (0, 0, 0, 0, 0);
    let (mut terms, mut words, mut empty_keys) = (0_u64, 0_u64, 0_u64);
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut done = false;
    while !done {
        let read = reader.read(&mut buffer).expect("the text reads");
        done = read == 0;
        splitter.feed(&buffer[..read]);
        let mut batch: Vec<String> = std::iter::from_fn(|| splitter.next_line())
            .map(|line| line.expect("valid UTF-8"))
            .collect();
        if done {
            batch.extend(splitter.finish().map(|line| line.expect("valid UTF-8")));
        }
        for line in batch {
            if line.is_empty() || header.absorb(&line) {
                continue;
            }
            match parse_line(&line) {
                Ok(parsed) => {
                    lines += 1;
                    parts += parsed.part_count();
                    for part in parsed.german.iter().chain(&parsed.english) {
                        for synonym in &part.synonyms {
                            abbreviations += synonym.abbreviations.len();
                            alternatives += synonym.alternatives.len();
                        }
                    }
                    for term in terms_of(&parsed) {
                        terms += 1;
                        empty_keys += u64::from(term.key.is_empty());
                        words += crate::rows::inner_words(&term.key).count() as u64;
                    }
                }
                Err(error) => {
                    malformed += 1;
                    eprintln!("malformed: {error}: {line}");
                }
            }
        }
    }
    eprintln!(
        "lines {lines}, parts {parts}, malformed {malformed}, abbreviations {abbreviations}, alternatives {alternatives}, terms {terms}, inner words {words}"
    );
    let stats = header.stats.expect("the header has its Stats line");
    assert_eq!(lines, stats.main as usize);
    assert_eq!(parts, stats.entries as usize);
    assert_eq!(malformed, 0);
    assert_eq!(empty_keys, 0);
}
