// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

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

#[test]
fn details_are_not_searched() {
    let mut record = Record::new(Level::Error, Origin::Host, "t", "m");
    record.details = vec![Detail::text_named("note", "needle")];
    assert!(!record.haystack().contains("needle"));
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

#[test]
fn the_haystack_holds_message_target_gadget_and_fields_lowercase() {
    let mut record = Record::new(Level::Info, Origin::Host, "gadget.load", "Loaded Foo");
    record.gadget = Some("Hello-World".into());
    record
        .fields
        .push(("Cache".into(), Value::Text("miss".into())));
    let haystack = record.haystack();
    for needle in ["loaded foo", "gadget.load", "hello-world", "cache=miss"] {
        assert!(haystack.contains(needle), "{needle} in {haystack}");
    }
}
