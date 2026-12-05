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
fn the_search_goes_on_after_a_first_letter_that_starts_no_match() {
    let n = needle("aab");
    assert!(n.found_in("aaab"));
    assert!(n.found_in("a aA aAB"));
    assert!(n.found_in("xaab"));
    assert!(!n.found_in("aa ab a aa"));
}

#[test]
fn a_match_at_the_very_end_of_the_haystack_is_found() {
    assert!(needle("end").found_in("the END"));
    assert!(needle("d").found_in("end"));
    assert!(needle("end").found_in("end"));
    assert!(!needle("end").found_in("en"));
}

#[test]
fn a_first_letter_too_near_the_end_for_the_whole_needle_is_not_a_match() {
    assert!(!needle("abc").found_in("xxab"));
    assert!(!needle("abc").found_in("xxa"));
    assert!(!needle("abc").found_in("ab ab"));
}

#[test]
fn a_first_letter_in_either_case_starts_a_match() {
    let n = needle("xyz");
    assert!(n.found_in("..Xyz"));
    assert!(n.found_in("..xYz"));
    assert!(n.found_in("..XYZ"));
    let digits = needle("42");
    assert!(digits.found_in("a 42 b"));
    assert!(!digits.found_in("a 24 b"));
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

// ---- which printed values the needle can occur in -------------

fn kinds_for(text: &str) -> Vec<Printed> {
    let n = needle(text);
    Printed::ALL
        .into_iter()
        .filter(|&kind| n.can_occur_in(kind))
        .collect()
}

#[test]
fn a_word_with_letters_no_value_prints_skips_every_kind() {
    for text in ["error", "größe", "status", "x", "REcord"] {
        assert_eq!(kinds_for(text), [], "{text}");
    }
}

#[test]
fn digits_can_occur_in_every_kind_but_flag() {
    assert_eq!(
        kinds_for("12"),
        [Printed::Int, Printed::Float, Printed::Duration]
    );
}

#[test]
fn a_minus_sign_can_occur_in_int_and_float() {
    assert_eq!(kinds_for("-3"), [Printed::Int, Printed::Float]);
}

#[test]
fn a_dot_can_occur_in_float_and_duration() {
    assert_eq!(kinds_for(".5"), [Printed::Float, Printed::Duration]);
}

#[test]
fn a_unit_can_occur_in_a_duration_only() {
    assert_eq!(kinds_for("ms"), [Printed::Duration]);
    assert_eq!(kinds_for("us"), [Printed::Duration]);
    assert_eq!(kinds_for("12.4 ms"), [Printed::Duration]);
    // A lone `s` is also in `false`.
    assert_eq!(kinds_for("s"), [Printed::Flag, Printed::Duration]);
}

#[test]
fn a_space_can_occur_in_a_duration_only() {
    assert_eq!(kinds_for(" "), [Printed::Duration]);
}

#[test]
fn infinity_and_not_a_number_can_occur_in_a_float_only() {
    assert_eq!(kinds_for("nan"), [Printed::Float]);
    assert_eq!(kinds_for("NaN"), [Printed::Float]);
    assert_eq!(kinds_for("inf"), [Printed::Float]);
    assert_eq!(kinds_for("-inf"), [Printed::Float]);
}

#[test]
fn a_flag_needs_the_needle_to_be_part_of_true_or_false() {
    for text in ["true", "false", "ru", "als", "e", "tr", "fal", "se"] {
        assert!(
            kinds_for(text).contains(&Printed::Flag),
            "{text} can occur in a flag"
        );
    }
    for text in ["tf", "truefalse", "eurt", "1", "tru e"] {
        assert!(
            !kinds_for(text).contains(&Printed::Flag),
            "{text} cannot occur in a flag"
        );
    }
}

#[test]
fn a_needle_with_a_character_the_kind_never_prints_skips_that_kind() {
    // `1x` has digits, but no kind prints an `x` after them.
    assert_eq!(kinds_for("1x"), []);
    // `ms` is a duration's, so an int and a float skip `1ms`.
    assert_eq!(kinds_for("1ms"), [Printed::Duration]);
}

#[test]
fn a_needle_across_the_equals_sign_looks_at_the_part_after_it() {
    // The part after the `=` has to start the printed value.
    assert_eq!(
        kinds_for("count=12"),
        [Printed::Int, Printed::Float, Printed::Duration]
    );
    assert_eq!(kinds_for("hit=tr"), [Printed::Flag]);
    assert_eq!(kinds_for("took=12.4 m"), [Printed::Duration]);
    assert_eq!(kinds_for("count=x"), []);
    // A flag's value starts with the whole part, not with a piece of it.
    assert_eq!(kinds_for("hit=ru"), []);
}

#[test]
fn an_empty_part_after_the_equals_sign_needs_no_printed_value() {
    // `spans` is true for any value then, which the caller gets from
    // an empty text.
    assert_eq!(kinds_for("count="), []);
    assert_eq!(kinds_for("="), []);
}

#[test]
fn the_kinds_follow_the_folded_needle() {
    assert_eq!(kinds_for("MS"), [Printed::Duration]);
    assert_eq!(kinds_for("NAN"), [Printed::Float]);
    assert_eq!(kinds_for("TRUE"), [Printed::Flag]);
}
