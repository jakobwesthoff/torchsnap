// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn key(kind: ThreadKind, id: &str) -> ThreadKey {
    ThreadKey::new(kind, id)
}

#[test]
fn a_key_is_written_as_its_kind_and_its_id() {
    assert_eq!(key(ThreadKind::Request, "12").to_string(), "request:12");
    assert_eq!(
        ThreadKey::new(ThreadKind::Session, 3_u64).to_string(),
        "session:3"
    );
    assert_eq!(key(ThreadKind::Install, "abc").to_string(), "install:abc");
}

#[test]
fn every_kind_has_its_own_name_that_parses_back() {
    for kind in ThreadKind::ALL {
        let written = key(kind, "7").to_string();
        assert_eq!(
            ThreadKey::parse(&written),
            Some(key(kind, "7")),
            "{written}"
        );
    }
    let mut names: Vec<_> = ThreadKind::ALL.iter().map(|kind| kind.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), ThreadKind::ALL.len());
}

#[test]
fn the_id_may_hold_colons() {
    assert_eq!(
        ThreadKey::parse("timer:clock:tick"),
        Some(key(ThreadKind::Timer, "clock:tick"))
    );
}

#[test]
fn text_that_is_no_key_does_not_parse() {
    let too_long = format!("request:{}", "x".repeat(MAX_THREAD_ID_BYTES + 1));
    for text in [
        "",
        "request",
        "request:",
        ":12",
        "banana:12",
        "Request:12",
        "request:1 2",
        "request:1\n2",
        "request:1,2",
        " request:12",
        too_long.as_str(),
    ] {
        assert_eq!(ThreadKey::parse(text), None, "{text:?}");
    }
}

#[test]
fn the_longest_id_still_parses() {
    let text = format!("request:{}", "x".repeat(MAX_THREAD_ID_BYTES));
    assert!(ThreadKey::parse(&text).is_some());
}

#[test]
fn a_list_holds_every_key_in_order_and_each_key_once() {
    assert_eq!(
        ThreadKey::parse_list("request:12,session:3"),
        Some(vec![
            key(ThreadKind::Request, "12"),
            key(ThreadKind::Session, "3")
        ])
    );
    assert_eq!(
        ThreadKey::parse_list("request:12, session:3 ,request:12"),
        Some(vec![
            key(ThreadKind::Request, "12"),
            key(ThreadKind::Session, "3")
        ])
    );
    assert_eq!(
        ThreadKey::parse_list("install:abc"),
        Some(vec![key(ThreadKind::Install, "abc")])
    );
}

#[test]
fn a_list_with_one_bad_part_is_no_list() {
    for text in [
        "",
        ",",
        "request:12,",
        "request:12,banana:1",
        "request:12 session:3",
    ] {
        assert_eq!(ThreadKey::parse_list(text), None, "{text:?}");
    }
}
