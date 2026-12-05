// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn needle(text: &str) -> Needle {
    Needle::new(text).expect("the test needle is not empty")
}

#[test]
fn empty_text_makes_no_needle() {
    assert_eq!(Needle::new(""), None);
}

#[test]
fn the_needle_is_folded_once_and_flags_ascii() {
    let ascii = needle("MiXeD");
    assert_eq!(ascii.as_str(), "mixed");
    assert!(ascii.ascii);
    let umlaut = needle("ÄPFEL");
    assert_eq!(umlaut.as_str(), "äpfel");
    assert!(!umlaut.ascii);
}

#[test]
fn an_ascii_needle_ignores_ascii_case_in_the_haystack() {
    let n = needle("Hello");
    assert!(n.found_in("say HELLO there"));
    assert!(n.found_in("hello"));
    assert!(n.found_in("xxhElLo"));
    assert!(!n.found_in("hell"));
    assert!(!n.found_in(""));
}

#[test]
fn a_needle_longer_than_the_haystack_is_not_found() {
    assert!(!needle("abcdef").found_in("abc"));
}

#[test]
fn an_ascii_needle_is_found_next_to_multi_byte_characters() {
    assert!(needle("größe").found_in("die GRÖSSE größe"));
    assert!(needle("abc").found_in("äabcö"));
    assert!(!needle("a").found_in("äö"));
}

#[test]
fn a_non_ascii_needle_ignores_case_of_non_ascii_letters() {
    assert!(needle("ä").found_in("Ä"));
    assert!(needle("Ä").found_in("ä"));
    assert!(needle("ÄNDERUNG").found_in("eine Änderung"));
    assert!(!needle("ä").found_in("a"));
    assert!(!needle("ä").found_in("plain ascii"));
}

#[test]
fn the_kelvin_sign_folds_to_k_so_an_ascii_needle_misses_it() {
    // `to_lowercase` maps U+212A to `k`, but the byte search compares
    // ASCII only, so a `k` typed by the user does not find it.
    assert!(!needle("k").found_in("\u{212A}"));
    assert!(needle("\u{212A}").found_in("K"));
}

#[test]
fn a_needle_spans_the_equals_sign_of_a_field() {
    assert!(needle("status=4").spans("status", "404"));
    assert!(needle("STATUS=404").spans("Status", "404"));
    assert!(needle("us=40").spans("status", "404"));
    assert!(needle("=").spans("k", "v"));
    assert!(needle("k=").spans("status-k", "v"));
    assert!(needle("=4").spans("k", "404"));
}

#[test]
fn a_needle_that_does_not_fit_around_the_equals_sign_does_not_span() {
    assert!(!needle("status=5").spans("status", "404"));
    assert!(!needle("tus=4").spans("status ", "404"));
    assert!(!needle("status=404x").spans("status", "404"));
    assert!(!needle("xstatus=4").spans("status", "404"));
    assert!(!needle("no equals").spans("no equals", "x"));
}

#[test]
fn a_needle_with_several_equals_signs_tries_each() {
    assert!(needle("a=b=c").spans("a", "b=c"));
    assert!(needle("y=z").spans("x=y", "z"));
}

#[test]
fn spanning_works_for_a_non_ascii_needle() {
    assert!(needle("ä=Ö").spans("Bä", "öl"));
    assert!(!needle("ä=Ö").spans("Ba", "öl"));
}
