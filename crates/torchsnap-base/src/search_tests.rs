// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn needle(text: &str) -> CaselessNeedle {
    CaselessNeedle::new(text).expect("the test needle is not empty")
}

#[test]
fn empty_text_makes_no_needle() {
    assert_eq!(CaselessNeedle::new(""), None);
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

/// What the search is defined to give: the haystack lower-cased as a
/// whole, then searched for the folded needle.
fn lowered_whole(needle: &CaselessNeedle, haystack: &str) -> bool {
    haystack.to_lowercase().contains(needle.as_str())
}

#[test]
fn a_non_ascii_needle_finds_what_the_lower_cased_haystack_contains() {
    // Characters whose lower case is several characters (`İ`), is context
    // dependent (`Σ`), has a second form (`ς`), or is a lone combining
    // mark (U+0307, which `İ` lower-cases to after an `i`).
    let alphabet = ["ß", "İ", "Σ", "σ", "ς", "ä", "a", "\u{307}"];
    let mut texts = vec![String::new()];
    let mut layer = vec![String::new()];
    for _ in 0..4 {
        layer = layer
            .iter()
            .flat_map(|text| alphabet.iter().map(move |letter| format!("{text}{letter}")))
            .collect();
        texts.extend(layer.iter().cloned());
    }
    let needles: Vec<CaselessNeedle> = texts
        .iter()
        .filter(|text| !text.is_empty() && text.chars().count() <= 3)
        .filter_map(|text| CaselessNeedle::new(text))
        .filter(|n| !n.ascii)
        .collect();
    for n in &needles {
        for haystack in &texts {
            assert_eq!(
                n.found_in(haystack),
                lowered_whole(n, haystack),
                "needle {:?} in {haystack:?}",
                n.as_str()
            );
        }
    }
}

#[test]
fn a_match_that_crosses_the_pieces_the_haystack_is_lower_cased_in_is_found() {
    // The buffer holds 512 bytes, so a match at any of these offsets
    // starts in one piece and ends in the next.
    for fill in 440..540 {
        for needle_text in ["ÖLSTAND", "ä", "dÖl", "ÖLSTANDxÄ"] {
            let n = needle(needle_text);
            let folded = n.as_str().to_owned();
            let haystack = format!("Ä{}{folded}{}ß", "a".repeat(fill), "b".repeat(fill));
            assert_eq!(
                n.found_in(&haystack),
                lowered_whole(&n, &haystack),
                "{needle_text} after {fill}"
            );
            let (last_at, _) = folded.char_indices().last().expect("not empty");
            let missing = format!("Ä{}{}ß", "a".repeat(fill), &folded[..last_at]);
            assert_eq!(
                n.found_in(&missing),
                lowered_whole(&n, &missing),
                "{needle_text} cut short after {fill}"
            );
        }
    }
}

#[test]
fn a_haystack_of_characters_that_lower_case_to_several_fills_the_pieces_correctly() {
    let haystack = format!("{}ä", "İ".repeat(400));
    for needle_text in ["i\u{307}ä", "\u{307}ä", "i\u{307}i\u{307}ä", "ä", "äi"] {
        let n = needle(needle_text);
        assert_eq!(
            n.found_in(&haystack),
            lowered_whole(&n, &haystack),
            "{needle_text}"
        );
    }
}

#[test]
fn a_needle_longer_than_the_buffer_search_takes_still_gives_the_same_answer() {
    let text = "Ä".repeat(100);
    let n = needle(&text);
    assert!(n.as_str().len() > MAX_WINDOWED_NEEDLE);
    let haystack = format!("x{}y", "ä".repeat(100));
    assert!(n.found_in(&haystack));
    assert!(!n.found_in(&format!("x{}y", "ä".repeat(99))));
}

#[test]
fn a_capital_sigma_ending_a_word_lower_cases_to_the_final_form() {
    // `to_lowercase` on a whole string reads `Σ` at the end of a word as
    // `ς`; a needle typed the same way folds the same way.
    assert!(needle("ΟΔΥΣΣΕΑΣ").found_in("ΟΔΥΣΣΕΑΣ"));
    assert!(needle("οδυσσεας").found_in("ΟΔΥΣΣΕΑΣ"));
    assert!(needle("οδυσσεας").found_in("Οδυσσέας ΟΔΥΣΣΕΑΣ"));
    assert!(!needle("οδυσσεασ").found_in("ΟΔΥΣΣΕΑΣ"));
    assert!(needle("σσ").found_in("ΑΣΣΑ"));
}

#[test]
fn a_character_that_lower_cases_to_two_is_searched_through_both() {
    // `İ` becomes `i` followed by U+0307.
    assert!(needle("i\u{307}x").found_in("İX"));
    assert!(needle("\u{307}x").found_in("İX"));
    assert!(needle("äi").found_in("ÄİX"));
    assert!(!needle("ä\u{307}").found_in("ÄI"));
}

#[test]
fn the_kelvin_sign_folds_to_k_so_an_ascii_needle_misses_it() {
    // `to_lowercase` maps U+212A to `k`, but the byte search compares
    // ASCII only, so a `k` typed by the user does not find it.
    assert!(!needle("k").found_in("\u{212A}"));
    assert!(needle("\u{212A}").found_in("K"));
}

#[test]
fn a_needle_that_holds_the_earlier_one_narrows_it() {
    assert!(needle("err").narrows(&needle("er")));
    assert!(needle("err").narrows(&needle("rr")));
    assert!(needle("ERR").narrows(&needle("er")));
    assert!(needle("err").narrows(&needle("err")));
    assert!(needle("größe").narrows(&needle("ö")));
    assert!(needle("a=b").narrows(&needle("=b")));
}

#[test]
fn a_needle_that_does_not_hold_the_earlier_one_does_not_narrow_it() {
    assert!(!needle("er").narrows(&needle("err")));
    assert!(!needle("erx").narrows(&needle("err")));
    assert!(!needle("x").narrows(&needle("err")));
}

#[test]
fn an_ascii_needle_is_not_narrowed_into_one_with_other_characters() {
    // `äk` finds the Kelvin sign through lower-casing, `k` does not.
    assert!(!needle("äk").narrows(&needle("k")));
    assert!(needle("kä").narrows(&needle("ä")));
    assert!(needle("kä").narrows(&needle("kä")));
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

// ---- searching an item ------------------------------------------

/// A value that writes `text` and can say what it may contain through
/// `holds`.
struct Value {
    text: &'static str,
    holds: fn(&str) -> bool,
}

impl LazyText for Value {
    fn write(&self, out: &mut String) {
        out.push_str(self.text);
    }

    fn may_contain(&self, needle: &str) -> bool {
        (self.holds)(needle)
    }
}

/// An item with every kind of haystack.
struct Entry {
    message: &'static str,
    fields: Vec<(&'static str, Value)>,
    lazy: Option<Value>,
}

impl Searchable for Entry {
    fn haystacks(&self) -> impl Iterator<Item = Haystack<'_>> {
        std::iter::once(Haystack::Text(self.message))
            .chain(self.lazy.as_ref().map(|lazy| Haystack::Lazy(lazy)))
            .chain(self.fields.iter().map(|(key, value)| Haystack::Field {
                key,
                value: FieldValue::Lazy(value),
            }))
    }
}

fn anything(_: &str) -> bool {
    true
}

fn digits_only(needle: &str) -> bool {
    needle.chars().all(|c| c.is_ascii_digit())
}

fn never(_: &str) -> bool {
    false
}

fn entry(fields: Vec<(&'static str, Value)>) -> Entry {
    Entry {
        message: "Hello",
        fields,
        lazy: None,
    }
}

fn found(item: &Entry, text: &str) -> bool {
    needle(text).matches(item, &mut String::new())
}

#[test]
fn a_needle_is_looked_for_in_each_kind_of_haystack() {
    let item = Entry {
        message: "Hello",
        fields: vec![(
            "Status",
            Value {
                text: "Okay",
                holds: anything,
            },
        )],
        lazy: Some(Value {
            text: "Thread:12",
            holds: anything,
        }),
    };
    for text in ["HELLO", "thread:1", "STATUS", "okay", "status=ok", "=OKAY"] {
        assert!(found(&item, text), "{text}");
    }
    for text in ["hello thread", "okay thread", "status=hello", "absent"] {
        assert!(!found(&item, text), "{text}");
    }
}

#[test]
fn an_item_without_haystacks_matches_nothing() {
    let item = Entry {
        message: "",
        fields: Vec::new(),
        lazy: None,
    };
    assert!(!found(&item, "x"));
}

#[test]
fn a_lazy_haystack_that_cannot_hold_the_needle_is_not_written() {
    struct Panics;
    impl LazyText for Panics {
        fn write(&self, _: &mut String) {
            panic!("the value was written");
        }
        fn may_contain(&self, _: &str) -> bool {
            false
        }
    }
    struct Item;
    impl Searchable for Item {
        fn haystacks(&self) -> impl Iterator<Item = Haystack<'_>> {
            [
                Haystack::Lazy(&Panics),
                Haystack::Field {
                    key: "k",
                    value: FieldValue::Lazy(&Panics),
                },
            ]
            .into_iter()
        }
    }
    assert!(!needle("x").matches(&Item, &mut String::new()));
    assert!(needle("k").matches(&Item, &mut String::new()));
    // Ends in `=`, so needs no value.
    assert!(needle("k=").matches(&Item, &mut String::new()));
}

#[test]
fn a_value_is_written_when_the_part_after_the_equals_sign_may_start_it() {
    let item = entry(vec![(
        "count",
        Value {
            text: "4711",
            holds: digits_only,
        },
    )]);
    // `count=47` as a whole is no digit string, its part after `=` is.
    assert!(found(&item, "count=47"));
    assert!(!found(&item, "count=7"));
    assert!(!found(&item, "count=x"));
}

#[test]
fn one_scratch_buffer_serves_every_item_of_a_pass() {
    let n = needle("count=47");
    let mut scratch = String::new();
    let first = entry(vec![(
        "count",
        Value {
            text: "4711",
            holds: anything,
        },
    )]);
    let second = entry(vec![(
        "count",
        Value {
            text: "1",
            holds: anything,
        },
    )]);
    assert!(n.matches(&first, &mut scratch));
    assert!(!n.matches(&second, &mut scratch));
    assert!(n.matches(&first, &mut scratch));
}

/// The search written the plain way: write every value, fold both sides to
/// lower case and look at each part and each `=`.
fn matches_by_writing_everything(item: &Entry, needle: &str) -> bool {
    let needle = needle.to_lowercase();
    let in_part = |part: &str| part.to_lowercase().contains(&needle);
    in_part(item.message)
        || item.lazy.as_ref().is_some_and(|lazy| in_part(lazy.text))
        || item.fields.iter().any(|(key, value)| {
            in_part(key)
                || in_part(value.text)
                || needle.match_indices('=').any(|(at, _)| {
                    key.to_lowercase().ends_with(&needle[..at])
                        && value.text.to_lowercase().starts_with(&needle[at + 1..])
                })
        })
}

#[test]
fn skipping_a_value_that_cannot_hold_the_needle_gives_the_answer_of_writing_everything() {
    let item = Entry {
        message: "Größe",
        fields: vec![
            (
                "count",
                Value {
                    text: "-37",
                    holds: |needle| needle.chars().all(|c| c.is_ascii_digit() || c == '-'),
                },
            ),
            (
                "warm",
                Value {
                    text: "true",
                    holds: |needle| "true".contains(needle) || "false".contains(needle),
                },
            ),
            (
                "gap",
                Value {
                    text: "never",
                    holds: never,
                },
            ),
        ],
        lazy: None,
    };
    // `gap`'s value says it holds nothing, so the oracle gets an empty text
    // for it.
    let item_for_oracle = Entry {
        message: item.message,
        fields: item
            .fields
            .iter()
            .map(|(key, value)| {
                let text = if value.text == "never" {
                    ""
                } else {
                    value.text
                };
                (
                    *key,
                    Value {
                        text,
                        holds: anything,
                    },
                )
            })
            .collect(),
        lazy: None,
    };
    let alphabet: Vec<char> = "03-7 =eutrfalsöGgnc".chars().collect();
    let mut needles: Vec<String> = Vec::new();
    for &a in &alphabet {
        needles.push(a.to_string());
        for &b in &alphabet {
            needles.push(format!("{a}{b}"));
            for &c in &alphabet {
                needles.push(format!("{a}{b}{c}"));
            }
        }
    }
    for text in needles {
        assert_eq!(
            found(&item, &text),
            matches_by_writing_everything(&item_for_oracle, &text),
            "{text:?}"
        );
    }
}

// ---- narrowing while typing ---------------------------------------

fn narrowing_after(changes: impl FnOnce(&mut Narrowing)) -> Narrowing {
    let mut narrowing = Narrowing::default();
    changes(&mut narrowing);
    narrowing
}

/// Refilters over `all` with a pass for the numbers below 5, and says
/// whether the items of `all` were read.
fn refilter_reading(narrowing: &mut Narrowing, shown: &mut VecDeque<u32>) -> bool {
    let all = [1, 2, 3, 4, 5, 6, 7];
    let mut read = false;
    let items = all.iter().inspect(|_| read = true);
    narrowing.refilter(items, shown, |&item| item < 5);
    read
}

#[test]
fn an_extended_text_checks_the_shown_items_and_reads_nothing_else() {
    let mut narrowing = narrowing_after(|n| {
        n.needle_changed(Some(&needle("e")), Some(&needle("er")));
    });
    let mut shown: VecDeque<u32> = [1, 6, 3].into();
    assert!(!refilter_reading(&mut narrowing, &mut shown));
    assert_eq!(shown, [1, 3]);
}

#[test]
fn the_first_text_narrows_a_list_of_everything() {
    let mut narrowing = narrowing_after(|n| n.needle_changed(None, Some(&needle("e"))));
    let mut shown: VecDeque<u32> = [1, 6].into();
    assert!(!refilter_reading(&mut narrowing, &mut shown));
    assert_eq!(shown, [1]);
}

#[test]
fn a_shortened_or_cleared_text_reads_every_item() {
    for (old, new) in [
        (Some("err"), Some("er")),
        (Some("err"), None),
        (Some("a"), Some("b")),
    ] {
        let old = old.map(needle);
        let new = new.map(needle);
        let mut narrowing = narrowing_after(|n| n.needle_changed(old.as_ref(), new.as_ref()));
        let mut shown: VecDeque<u32> = [9].into();
        assert!(refilter_reading(&mut narrowing, &mut shown));
        assert_eq!(shown, [1, 2, 3, 4]);
    }
}

#[test]
fn a_text_extended_into_other_characters_reads_every_item() {
    // `äk` finds the Kelvin sign that `k` misses.
    let mut narrowing =
        narrowing_after(|n| n.needle_changed(Some(&needle("k")), Some(&needle("äk"))));
    let mut shown: VecDeque<u32> = [9].into();
    assert!(refilter_reading(&mut narrowing, &mut shown));
    assert_eq!(shown, [1, 2, 3, 4]);
}

#[test]
fn two_extensions_before_a_refilter_still_narrow_the_list() {
    let mut narrowing = narrowing_after(|n| {
        n.needle_changed(Some(&needle("e")), Some(&needle("er")));
        n.needle_changed(Some(&needle("er")), Some(&needle("err")));
    });
    let mut shown: VecDeque<u32> = [1, 6].into();
    assert!(!refilter_reading(&mut narrowing, &mut shown));
    assert_eq!(shown, [1]);
}

#[test]
fn a_shortened_text_before_an_extension_reads_every_item() {
    let mut narrowing = narrowing_after(|n| {
        n.needle_changed(Some(&needle("er")), Some(&needle("e")));
        n.needle_changed(Some(&needle("e")), Some(&needle("er")));
    });
    let mut shown: VecDeque<u32> = [9].into();
    assert!(refilter_reading(&mut narrowing, &mut shown));
    assert_eq!(shown, [1, 2, 3, 4]);
}

#[test]
fn a_list_that_is_exact_again_narrows_the_next_extension() {
    let mut narrowing = narrowing_after(|n| n.needle_changed(None, Some(&needle("e"))));
    let mut shown: VecDeque<u32> = [1, 6].into();
    refilter_reading(&mut narrowing, &mut shown);
    narrowing.needle_changed(Some(&needle("e")), Some(&needle("er")));
    assert!(!refilter_reading(&mut narrowing, &mut shown));
}

#[test]
fn items_that_changed_under_a_narrowed_list_read_every_item() {
    let mut narrowing = narrowing_after(|n| {
        n.needle_changed(Some(&needle("e")), Some(&needle("er")));
        n.items_changed();
    });
    let mut shown: VecDeque<u32> = [9].into();
    assert!(refilter_reading(&mut narrowing, &mut shown));
}

#[test]
fn items_that_changed_under_an_exact_list_leave_it_exact() {
    let mut narrowing = Narrowing::default();
    narrowing.items_changed();
    narrowing.needle_changed(Some(&needle("e")), Some(&needle("er")));
    let mut shown: VecDeque<u32> = [1, 6].into();
    assert!(!refilter_reading(&mut narrowing, &mut shown));
}

#[test]
fn an_invalidated_list_reads_every_item_and_a_text_after_it_does_too() {
    let mut narrowing = narrowing_after(|n| {
        n.invalidate();
        n.needle_changed(Some(&needle("e")), Some(&needle("er")));
    });
    let mut shown: VecDeque<u32> = [9].into();
    assert!(refilter_reading(&mut narrowing, &mut shown));
    assert_eq!(shown, [1, 2, 3, 4]);
}

#[test]
fn a_refilter_leaves_the_list_exact() {
    let mut narrowing = narrowing_after(|n| n.invalidate());
    let mut shown = VecDeque::new();
    refilter_reading(&mut narrowing, &mut shown);
    assert_eq!(narrowing, Narrowing::default());
}
