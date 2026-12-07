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

// =========================================================
// Search on the real file
// =========================================================

/// The queries of the plan's latency check, and a few that stress the
/// classes: a headword with many forms, a word with an umlaut, a phrase.
const QUERIES: [&str; 14] = [
    "s",
    "a",
    "sc",
    "be",
    "sch",
    "ein",
    "run",
    "laufen",
    "schon",
    "strasse",
    "mueller",
    "to run",
    "sich freuen",
    "jdn abholen",
];

#[test]
#[ignore = "needs TORCHSNAP_DING_FILE"]
fn every_query_of_the_latency_check_answers_in_under_twenty_milliseconds() {
    use std::time::{Duration, Instant};

    use torchsnap_gadget_sdk::sql_storage;
    use torchsnap_gadget_sdk::testing;

    use crate::display::{Entry, Query, Side, row_text};
    use crate::import::{Import, Outcome, SourceInfo, SystemClock};
    use crate::search::{SEARCH_LIMIT, search};
    use crate::sql::SqlValue;

    let path = std::env::var("TORCHSNAP_DING_FILE").expect("TORCHSNAP_DING_FILE names the file");
    testing::fakes()
        .load_manifest(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the manifest loads");
    let db = sql_storage::connection();
    let mut import = Import::new(
        source::open(std::fs::read(path).expect("the file reads")),
        SystemClock::new(),
        SourceInfo {
            name: "de-en".to_owned(),
            size: 0,
            imported_at: 0,
        },
    );
    let started = Instant::now();
    loop {
        match import.step(&db) {
            Outcome::Working(_) => {}
            Outcome::Finished(_) => break,
            Outcome::Failed(error) => panic!("{error}"),
        }
    }
    eprintln!("imported in {:?}", started.elapsed());

    let mut slowest = Duration::ZERO;
    for typed in QUERIES {
        // The first call fills SQLite's caches; the second is the one a
        // user feels, as the keystrokes of a word repeat their prefixes.
        search(&db, typed, SEARCH_LIMIT).expect("the search runs");
        let started = Instant::now();
        let result = search(&db, typed, SEARCH_LIMIT).expect("the search runs");
        let searched = started.elapsed();

        // The rows of the first screen: 20 entries read and rendered.
        let query = Query::new(typed).expect("the query has a key");
        let started = Instant::now();
        let ids: Vec<SqlValue> = result
            .hits
            .iter()
            .take(20)
            .map(|hit| SqlValue::Integer(hit.entry_id))
            .collect();
        let placeholders = vec!["?"; ids.len()].join(", ");
        let rows = db
            .query(
                &format!("SELECT id, line, de, en FROM entry WHERE id IN ({placeholders})"),
                &ids,
            )
            .expect("the entries read");
        for hit in result.hits.iter().take(20) {
            let row = rows
                .iter()
                .find(|row| row[0] == SqlValue::Integer(hit.entry_id))
                .expect("the hit's entry exists");
            let (
                SqlValue::Integer(id),
                SqlValue::Integer(line),
                SqlValue::Text(de),
                SqlValue::Text(en),
            ) = (&row[0], &row[1], &row[2], &row[3])
            else {
                panic!("an entry row has its columns");
            };
            let entry = Entry::parse(*id, *line, de, en).expect("an entry parses");
            row_text(
                &entry,
                hit.part as usize,
                Side::of_language(hit.language),
                hit.variant,
                &query,
            );
        }
        let rendered = started.elapsed();
        eprintln!(
            "{typed:>12}: {:>4} hits, search {searched:?}, first rows {rendered:?}",
            result.hits.len()
        );
        slowest = slowest.max(searched + rendered);
    }
    assert!(
        slowest < Duration::from_millis(20),
        "the slowest query took {slowest:?}"
    );
}
