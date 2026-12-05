// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::thread::{MAX_THREAD_ID_BYTES, ThreadKind};
use torchsnap_base::search::CaselessNeedle;

#[test]
fn text_within_the_cap_is_kept_whole() {
    assert_eq!(cut_middle("short".into(), 64), "short");
}

#[test]
fn a_long_message_keeps_its_first_and_last_characters() {
    let long = format!("first{}last", "x".repeat(1024 * 1024));
    let cut = cut_middle(long, MAX_MESSAGE_BYTES);
    assert!(cut.len() <= MAX_MESSAGE_BYTES, "len {}", cut.len());
    assert!(cut.starts_with("first"));
    assert!(cut.ends_with("last"));
    assert!(cut.contains("bytes left out"));
}

#[test]
fn the_cut_counts_exactly_the_bytes_it_left_out() {
    let long = "a".repeat(1000);
    let cut = cut_middle(long, 100);
    let kept: usize = cut.chars().filter(|c| *c == 'a').count();
    let left: usize = cut
        .split("(")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .expect("marker names a count");
    assert_eq!(kept + left, 1000);
}

#[test]
fn cuts_fall_on_character_boundaries() {
    let long = "\u{00e4}".repeat(4000);
    let cut = cut_middle(long, 101);
    assert!(cut.len() <= 101);
    assert!(cut.starts_with('\u{00e4}') && cut.ends_with('\u{00e4}'));
}

#[test]
fn a_record_gets_every_cap_on_its_way_in() {
    let mut record = Record::new(Level::Info, Origin::Host, "t", "m".repeat(10_000));
    record.fields = (0..40)
        .map(|i| {
            (
                format!("key{}", "k".repeat(100)) + &i.to_string(),
                Value::Text("v".repeat(2000)),
            )
        })
        .collect();
    let record = record.capped();
    assert_eq!(record.fields.len(), 40, "no count cap");
    assert!(record.message.len() <= MAX_MESSAGE_BYTES);
    for (key, value) in &record.fields {
        assert!(key.len() <= MAX_KEY_BYTES);
        let Value::Text(text) = value else {
            panic!("text")
        };
        assert!(text.len() <= MAX_TEXT_VALUE_BYTES);
    }
}

fn record_with_fields(count: usize, text_bytes: usize) -> Record {
    let mut record = Record::new(Level::Info, Origin::Guest, "t", "m");
    record.fields = (0..count)
        .map(|n| (format!("k{n:04}"), Value::Text("v".repeat(text_bytes))))
        .collect();
    record
}

#[test]
fn a_record_within_the_budget_is_not_fitted() {
    let record = record_with_fields(40, 10);
    let budget = record.payload_bytes();

    assert_eq!(record.clone().fit_to(budget), record);
}

#[test]
fn a_record_over_the_budget_loses_its_last_fields_and_says_how_many() {
    let record = record_with_fields(1000, 100);
    let budget = 10_000;

    let fitted = record.clone().fit_to(budget);

    assert!(
        fitted.payload_bytes() <= budget,
        "{}",
        fitted.payload_bytes()
    );
    let (marker, kept) = fitted.fields.split_last().expect("a marker field");
    assert_eq!(marker.0, FIELDS_LEFT_OUT_KEY);
    assert_eq!(
        marker.1,
        Value::Int((record.fields.len() - kept.len()) as i64)
    );
    assert_eq!(kept, &record.fields[..kept.len()], "the head is kept");
    assert!(
        kept.len() > 50,
        "most of the budget is used: {}",
        kept.len()
    );
}

#[test]
fn a_fitted_record_is_not_cut_further_by_a_second_fit() {
    let fitted = record_with_fields(1000, 100).fit_to(10_000);

    assert_eq!(fitted.clone().fit_to(10_000), fitted);
}

#[test]
fn a_record_over_the_budget_without_fields_gets_no_marker() {
    let mut record = Record::new(Level::Info, Origin::Host, "t", "m".repeat(1000));
    record.fields.clear();

    let fitted = record.clone().fit_to(10);

    assert_eq!(fitted, record);
}

#[test]
fn a_record_whose_message_alone_exceeds_the_budget_drops_every_field() {
    let mut record = record_with_fields(5, 10);
    record.message = "m".repeat(1000);

    let fitted = record.fit_to(100);

    assert_eq!(
        fitted.fields,
        [(FIELDS_LEFT_OUT_KEY.to_owned(), Value::Int(5))]
    );
}

#[test]
fn a_record_keeps_four_details_and_counts_their_text_against_the_buffer() {
    let mut record = Record::new(Level::Error, Origin::Host, "t", "m");
    record.details = (0..6)
        .map(|n| Detail::text_named(format!("d{n}"), "x".repeat(100)))
        .collect();
    let before = record.payload_bytes();
    let record = record.capped();
    assert_eq!(record.details.len(), MAX_DETAILS);
    assert!(record.payload_bytes() < before);
    assert_eq!(
        record.payload_bytes(),
        1 + 1 + 4 * (2 + 100),
        "message, target and four details"
    );
}

fn matches(record: &Record, text: &str) -> bool {
    let needle = CaselessNeedle::new(text).expect("the test needle is not empty");
    record.matches(&needle, &mut String::new())
}

#[test]
fn details_are_not_searched() {
    let mut record = Record::new(Level::Error, Origin::Host, "t", "m");
    record.details = vec![Detail::text_named("note", "needle")];
    assert!(!matches(&record, "needle"));
}

#[test]
fn unsigned_values_above_i64_max_become_text() {
    assert_eq!(5u64.to_value(), Value::Int(5));
    assert_eq!(u64::MAX.to_value(), Value::Text(u64::MAX.to_string()));
}

#[test]
fn durations_print_in_the_unit_that_fits() {
    assert_eq!(format_duration(Duration::from_micros(850)), "850 us");
    assert_eq!(format_duration(Duration::from_micros(12_400)), "12.4 ms");
    assert_eq!(format_duration(Duration::from_millis(3210)), "3.21 s");
}

/// A record with something to find in every part.
fn searched_record() -> Record {
    let mut record = Record::new(Level::Info, Origin::Host, "gadget.load", "Loaded Foo");
    record.gadget = Some("Hello-World".into());
    record.fields = vec![
        ("Cache".into(), Value::Text("miss".into())),
        ("Note".into(), Value::Text("two words".into())),
        ("count".into(), Value::Int(4711)),
        ("ratio".into(), Value::Float(0.25)),
        ("warm".into(), Value::Flag(true)),
        (
            "took".into(),
            Value::Duration(Duration::from_micros(12_400)),
        ),
    ];
    record
}

#[test]
fn a_needle_matches_in_each_part_of_a_record_ignoring_case() {
    let record = searched_record();
    for (part, needle) in [
        ("message", "LOADED fo"),
        ("target", "Gadget.LOAD"),
        ("gadget", "hello-WORLD"),
        ("key", "cache"),
        ("text value", "MISS"),
    ] {
        assert!(matches(&record, needle), "{part}: {needle}");
    }
}

#[test]
fn a_needle_matches_a_non_ascii_letter_of_either_case() {
    let mut record = Record::new(Level::Info, Origin::Host, "t", "Größe der Änderung");
    record.fields = vec![("Bär".into(), Value::Text("Öl".into()))];
    for needle in [
        "größe",
        "GRÖßE",
        "änderung",
        "ÄNDERUNG",
        "bär",
        "BÄR=ÖL",
        "öl",
    ] {
        assert!(matches(&record, needle), "{needle}");
    }
    assert!(!matches(&record, "grösse"));
}

#[test]
fn a_needle_that_is_nowhere_does_not_match() {
    let record = searched_record();
    for needle in ["absent", "loaded foo x", "cache=hit", "count=4712"] {
        assert!(!matches(&record, needle), "{needle}");
    }
    assert!(!matches(
        &Record::new(Level::Info, Origin::Host, "t", "m"),
        "x"
    ));
}

#[test]
fn a_needle_runs_across_the_equals_sign_of_a_field_only() {
    let record = searched_record();
    for needle in [
        "cache=miss",
        "che=mi",
        "CACHE=",
        "=miss",
        "count=47",
        "took=12.4 ms",
    ] {
        assert!(matches(&record, needle), "{needle}");
    }
}

#[test]
fn a_needle_does_not_run_across_two_other_parts() {
    let record = searched_record();
    for (across, needle) in [
        ("message and target", "foo gadget.load"),
        ("target and gadget", "load hello"),
        ("message and gadget", "foo hello-world"),
        ("gadget and key", "world cache"),
        ("two fields", "miss note"),
        ("value and next key", "miss=note"),
    ] {
        assert!(!matches(&record, needle), "{across}: {needle}");
    }
}

#[test]
fn numbers_flags_and_durations_match_as_the_row_prints_them() {
    let record = searched_record();
    for needle in ["4711", "471", "0.25", "true", "12.4 ms", "12.4"] {
        assert!(matches(&record, needle), "{needle}");
    }
    for needle in ["false", "12400", "0.250"] {
        assert!(!matches(&record, needle), "{needle}");
    }
}

#[test]
fn a_text_value_is_searched_as_it_is_without_the_quotes_the_row_adds() {
    let record = searched_record();
    assert!(matches(&record, "two words"));
    assert!(matches(&record, "note=two words"));
    assert!(!matches(&record, "\"two words\""));
    assert!(!matches(&record, "note=\"two"));
}

#[test]
fn one_scratch_buffer_serves_every_record_of_a_pass() {
    let needle = CaselessNeedle::new("count=47").expect("not empty");
    let mut scratch = String::new();
    let first = searched_record();
    let mut second = searched_record();
    second.fields = vec![("count".into(), Value::Int(1))];
    assert!(first.matches(&needle, &mut scratch));
    assert!(!second.matches(&needle, &mut scratch));
    assert!(first.matches(&needle, &mut scratch));
}

// ---- values that are not text ----------------------------------

/// One field of each kind and of each printed shape: a negative `Int`,
/// a negative, an infinite and a not-a-number `Float`, both `Flag`s and
/// a `Duration` in each unit.
fn printed_values_record() -> Record {
    let mut record = Record::new(Level::Info, Origin::Host, "t", "m");
    record.fields = vec![
        ("count".into(), Value::Int(-37)),
        ("neg".into(), Value::Float(-0.5)),
        ("top".into(), Value::Float(f64::INFINITY)),
        ("low".into(), Value::Float(f64::NEG_INFINITY)),
        ("gap".into(), Value::Float(f64::NAN)),
        ("warm".into(), Value::Flag(true)),
        ("cold".into(), Value::Flag(false)),
        ("fast".into(), Value::Duration(Duration::from_micros(850))),
        ("mid".into(), Value::Duration(Duration::from_micros(12_400))),
        (
            "slow".into(),
            Value::Duration(Duration::from_micros(3_210_000)),
        ),
    ];
    record
}

/// The filter's contract written the plain way: format every value, fold
/// both sides to lower case and look at each part and each `=`.
fn matches_by_formatting_everything(record: &Record, needle: &str) -> bool {
    let needle = needle.to_lowercase();
    let in_part = |part: &str| part.to_lowercase().contains(&needle);
    in_part(&record.message)
        || in_part(&record.target)
        || record.gadget.as_deref().is_some_and(in_part)
        || record.fields.iter().any(|(key, value)| {
            let value = match value {
                Value::Text(text) => text.clone(),
                other => other.to_string(),
            };
            in_part(key)
                || in_part(&value)
                || needle.match_indices('=').any(|(at, _)| {
                    key.to_lowercase().ends_with(&needle[..at])
                        && value.to_lowercase().starts_with(&needle[at + 1..])
                })
        })
}

#[test]
fn a_needle_no_printed_value_can_hold_matches_nothing_there() {
    let record = printed_values_record();
    for needle in [
        "error",
        "größe",
        "x",
        "tf",
        "truefalse",
        "eurt",
        "k=x",
        "hit=ru",
    ] {
        assert!(!matches(&record, needle), "{needle}");
    }
}

#[test]
fn a_needle_that_a_printed_value_holds_still_matches() {
    let record = printed_values_record();
    for needle in [
        "-3", "37", "-37", "-0.5", ".5", "0.", "inf", "-inf", "nan", "NaN", "true", "ru", "tr",
        "false", "als", "850 us", "us", "ms", "12.4 ms", ".4 m", "3.21 s", "s", " ", "e",
    ] {
        assert!(matches(&record, needle), "{needle}");
    }
}

#[test]
fn a_needle_across_the_equals_sign_of_a_printed_value_still_matches() {
    let record = printed_values_record();
    for needle in [
        "count=-3",
        "ount=-37",
        "neg=-0.5",
        "top=inf",
        "low=-i",
        "gap=nan",
        "gap=N",
        "warm=tr",
        "warm=true",
        "cold=fal",
        "fast=850 u",
        "mid=12.4 ms",
        "slow=3.21 s",
        "count=",
        "WARM=",
        "=-37",
        "=nan",
    ] {
        assert!(matches(&record, needle), "{needle}");
    }
    for needle in [
        "count=3",
        "warm=ru",
        "warm=false",
        "cold=tr",
        "fast=ms",
        "gap=-",
        "gap=x",
    ] {
        assert!(!matches(&record, needle), "{needle}");
    }
}

#[test]
fn skipping_the_formatting_gives_the_answer_of_formatting_everything() {
    let record = printed_values_record();
    // Every needle of up to three characters over the characters the
    // values print, the words they print and the signs in between.
    let alphabet: Vec<char> = "0123-. =eutrfalsimnA".chars().collect();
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
    for text in ["count=-37", "warm=true", "gap=NaN", "mid=12.4 ms"] {
        needles.push(text.into());
    }
    for needle in needles {
        assert_eq!(
            matches(&record, &needle),
            matches_by_formatting_everything(&record, &needle),
            "{needle:?}"
        );
    }
}

// ---- which values a needle can occur in ------------------------

/// The kinds of `Value` (by the name of their field) a needle can occur in,
/// out of one of each kind.
fn kinds_for(text: &str) -> Vec<&'static str> {
    let kinds = [
        ("int", Value::Int(1)),
        ("float", Value::Float(1.0)),
        ("flag", Value::Flag(true)),
        ("duration", Value::Duration(Duration::from_micros(1))),
    ];
    kinds
        .into_iter()
        .filter(|(_, value)| value.may_contain(&text.to_lowercase()))
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn a_word_with_letters_no_value_writes_can_occur_in_no_kind() {
    for text in ["error", "größe", "status", "x", "REcord"] {
        assert_eq!(kinds_for(text), [] as [&str; 0], "{text}");
    }
}

#[test]
fn digits_can_occur_in_every_kind_but_flag() {
    assert_eq!(kinds_for("12"), ["int", "float", "duration"]);
}

#[test]
fn a_minus_sign_can_occur_in_int_and_float() {
    assert_eq!(kinds_for("-3"), ["int", "float"]);
}

#[test]
fn a_dot_can_occur_in_float_and_duration() {
    assert_eq!(kinds_for(".5"), ["float", "duration"]);
}

#[test]
fn a_unit_or_a_space_can_occur_in_a_duration_only() {
    assert_eq!(kinds_for("ms"), ["duration"]);
    assert_eq!(kinds_for("us"), ["duration"]);
    assert_eq!(kinds_for("12.4 ms"), ["duration"]);
    assert_eq!(kinds_for(" "), ["duration"]);
    // A lone `s` is also in `false`.
    assert_eq!(kinds_for("s"), ["flag", "duration"]);
}

#[test]
fn infinity_and_not_a_number_can_occur_in_a_float_only() {
    for text in ["nan", "NaN", "inf", "-inf"] {
        assert_eq!(kinds_for(text), ["float"], "{text}");
    }
}

#[test]
fn a_flag_needs_the_needle_to_be_part_of_true_or_false() {
    for text in ["true", "false", "ru", "als", "e", "tr", "fal", "se"] {
        assert!(kinds_for(text).contains(&"flag"), "{text}");
    }
    for text in ["tf", "truefalse", "eurt", "1", "tru e"] {
        assert!(!kinds_for(text).contains(&"flag"), "{text}");
    }
}

#[test]
fn a_needle_with_a_character_the_kind_never_writes_is_not_in_that_kind() {
    assert_eq!(kinds_for("1x"), [] as [&str; 0]);
    assert_eq!(kinds_for("1ms"), ["duration"]);
}

#[test]
fn a_text_value_may_contain_anything() {
    assert!(Value::Text("x".into()).may_contain("anything at all"));
}

#[test]
fn a_value_writes_what_the_row_shows() {
    let mut out = String::from("old");
    Value::Duration(Duration::from_micros(12_400)).write(&mut out);
    assert_eq!(out, "old12.4 ms");
}

// ---- threads ---------------------------------------------------

fn threaded(threads: &[ThreadKey]) -> Record {
    let mut record = Record::new(Level::Info, Origin::Host, "t", "m");
    record.threads = threads.to_vec();
    record
}

#[test]
fn a_new_record_is_in_no_thread() {
    assert_eq!(Record::new(Level::Info, Origin::Host, "t", "m").threads, []);
}

#[test]
fn a_thread_id_is_cut_to_its_cap_on_the_way_in() {
    let long = ThreadKey::new(ThreadKind::Install, "x".repeat(10 * MAX_THREAD_ID_BYTES));
    let kept = ThreadKey::new(ThreadKind::Request, "12");

    let capped = threaded(&[long, kept.clone()]).capped();

    assert_eq!(capped.threads.len(), 2, "the count has no cap");
    assert_eq!(capped.threads[0].kind, ThreadKind::Install);
    assert!(capped.threads[0].id.len() <= MAX_THREAD_ID_BYTES);
    assert_eq!(capped.threads[1], kept);
}

#[test]
fn a_record_has_as_many_threads_as_it_was_given() {
    let many: Vec<_> = (0..500)
        .map(|n| ThreadKey::new(ThreadKind::Request, n))
        .collect();

    assert_eq!(threaded(&many).capped().threads, many);
}

#[test]
fn the_ids_of_the_threads_count_against_the_byte_bound() {
    let plain = threaded(&[]).payload_bytes();
    let with = threaded(&[
        ThreadKey::new(ThreadKind::Request, "12"),
        ThreadKey::new(ThreadKind::Install, "abcdef"),
    ])
    .payload_bytes();

    assert_eq!(with - plain, "request:12".len() + "install:abcdef".len());
}

#[test]
fn the_text_filter_finds_a_thread_as_its_kind_and_id_text() {
    let record = threaded(&[
        ThreadKey::new(ThreadKind::Request, "12"),
        ThreadKey::new(ThreadKind::Install, "Abc"),
    ]);

    for needle in [
        "request:12",
        "REQUEST",
        "est:1",
        "12",
        "install:abc",
        "t:12",
    ] {
        assert!(matches(&record, needle), "{needle}");
    }
    for needle in ["request:13", "12,install", "request:abc", "session"] {
        assert!(!matches(&record, needle), "{needle}");
    }
}

#[test]
fn a_record_in_no_thread_is_not_found_by_a_thread_text() {
    assert!(!matches(&threaded(&[]), "request:12"));
}

#[test]
fn a_non_ascii_thread_id_is_found_ignoring_case() {
    let record = threaded(&[ThreadKey::new(ThreadKind::Install, "Äpfel")]);

    assert!(matches(&record, "install:äpfel"));
    assert!(matches(&record, "ÄPF"));
}

#[test]
fn a_thread_is_written_as_its_kind_and_id() {
    let mut out = String::new();
    ThreadKey::new(ThreadKind::Request, "12").write(&mut out);
    assert_eq!(out, "request:12");
}
