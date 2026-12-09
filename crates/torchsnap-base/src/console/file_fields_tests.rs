// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::console::thread::ThreadKind;

fn text(key: &str, value: &str) -> (String, Value) {
    (key.to_owned(), Value::Text(value.to_owned()))
}

fn pairs(fields: Vec<(String, String)>) -> Vec<(String, String)> {
    fields
}

fn kv(key: &str, value: &str) -> (String, String) {
    (key.to_owned(), value.to_owned())
}

// ---- keys -----------------------------------------------------

#[test]
fn a_key_keeps_letters_digits_underscore_dot_and_dash() {
    assert_eq!(file_key("wasm_bytes-2.x"), "wasm_bytes-2.x");
}

#[test]
fn every_other_character_of_a_key_becomes_an_underscore() {
    assert_eq!(file_key("a b=c\nd\"e"), "a_b_c_d_e");
    assert_eq!(file_key("x stack"), "x_stack");
}

#[test]
fn an_empty_key_becomes_an_underscore_and_a_long_one_is_cut() {
    assert_eq!(file_key(""), "_");
    assert_eq!(file_key(&"k".repeat(200)).len(), MAX_KEY_BYTES);
}

// ---- durations ------------------------------------------------

#[test]
fn a_duration_is_written_without_a_space() {
    assert_eq!(file_duration(Duration::from_micros(850)), "850us");
    assert_eq!(file_duration(Duration::from_micros(12_400)), "12.4ms");
    assert_eq!(file_duration(Duration::from_millis(3210)), "3.21s");
}

// ---- values ---------------------------------------------------

#[test]
fn plain_fields_keep_their_order_and_text() {
    let fields = vec![
        text("binary", "mdfind"),
        ("count".to_owned(), Value::Int(3)),
        ("ok".to_owned(), Value::Flag(true)),
    ];

    assert_eq!(
        pairs(file_fields(Origin::Host, &fields)),
        [kv("binary", "mdfind"), kv("count", "3"), kv("ok", "true")]
    );
}

#[test]
fn a_duration_value_is_written_like_the_duration_of_a_record() {
    let fields = vec![(
        "load".to_owned(),
        Value::Duration(Duration::from_micros(12_400)),
    )];

    assert_eq!(file_fields(Origin::Host, &fields), [kv("load", "12.4ms")]);
}

#[test]
fn query_command_and_argv_are_written_with_their_value_for_host_and_gadget_alike() {
    for origin in [Origin::Host, Origin::Guest] {
        for key in ["query", "command", "argv"] {
            let fields = vec![text(key, "typed text")];
            assert_eq!(
                file_fields(origin, &fields),
                [kv(key, "\"typed text\"")],
                "{origin:?} {key}"
            );
        }
    }
}

#[test]
fn the_value_of_query_is_escaped_and_capped_like_any_other() {
    let fields = vec![text("query", "a\nb"), text("command", &"x".repeat(5000))];

    let written = file_fields(Origin::Guest, &fields);

    assert_eq!(written[0], kv("query", "a\\nb"));
    assert!(
        written[1].1.len() <= MAX_FILE_FIELD_BYTES + 2,
        "the cap plus the quotes: {}",
        written[1].1.len()
    );
}

#[test]
fn a_key_with_a_trailing_space_is_cleaned_and_shown() {
    let fields = vec![text("query ", "typed")];

    assert_eq!(file_fields(Origin::Guest, &fields), [kv("query_", "typed")]);
}

#[test]
fn a_value_is_one_escaped_line_that_keeps_its_url() {
    let fields = vec![text("note", "a\nb https://u:p@h.invalid/x?key=SECRET#f")];

    let written = file_fields(Origin::Host, &fields);

    assert_eq!(
        written[0].1,
        "\"a\\nb https://u:p@h.invalid/x?key=SECRET#f\""
    );
}

#[test]
fn a_value_with_a_space_or_a_quote_is_quoted_and_an_empty_one_too() {
    let fields = vec![
        text("a", "two words"),
        text("b", "say \"hi\""),
        text("c", ""),
        text("d", "x=y"),
        text("e", "plain"),
    ];

    let written = file_fields(Origin::Host, &fields);

    assert_eq!(written[0].1, "\"two words\"");
    assert_eq!(written[1].1, "\"say \\\"hi\\\"\"");
    assert_eq!(written[2].1, "\"\"");
    assert_eq!(written[3].1, "\"x=y\"");
    assert_eq!(written[4].1, "plain");
}

#[test]
fn a_value_is_cut_to_512_bytes_and_a_host_trap_to_4_kib() {
    let long = "x".repeat(10_000);
    let fields = vec![text("note", &long), text("trap", &long)];

    let host = file_fields(Origin::Host, &fields);

    assert!(
        host[0].1.len() <= MAX_FILE_FIELD_BYTES + 2,
        "{}",
        host[0].1.len()
    );
    assert!(
        host[1].1.len() > MAX_FILE_FIELD_BYTES + 2 && host[1].1.len() <= MAX_TRAP_FIELD_BYTES + 2,
        "{}",
        host[1].1.len()
    );
}

#[test]
fn a_gadget_field_named_trap_gets_the_gadget_cap() {
    let fields = vec![text("trap", &"x".repeat(10_000))];

    let guest = file_fields(Origin::Guest, &fields);

    assert!(
        guest[0].1.len() <= MAX_FILE_FIELD_BYTES + 2,
        "{}",
        guest[0].1.len()
    );
}

#[test]
fn every_field_is_written_and_a_long_key_is_cut() {
    let fields: Vec<_> = (0..40).map(|n| text(&format!("k{n}"), "v")).collect();

    assert_eq!(file_fields(Origin::Host, &fields).len(), 40);
    let long = vec![text(&"k".repeat(200), "v")];
    assert_eq!(file_fields(Origin::Guest, &long)[0].0.len(), MAX_KEY_BYTES);
}

#[test]
fn a_gadget_cannot_name_a_field_stack_or_duration() {
    let fields = vec![
        text("stack", "forged"),
        text("Duration", "1s"),
        text("stacks", "ok"),
    ];

    let guest = file_fields(Origin::Guest, &fields);

    assert_eq!(guest[0].0, "stack_");
    assert_eq!(guest[1].0, "Duration_");
    assert_eq!(guest[2].0, "stacks", "only the exact words are reserved");
    let host = file_fields(Origin::Host, &fields);
    assert_eq!(host[0].0, "stack", "the host's own keys are its own");
}

#[test]
fn a_key_with_a_line_break_gives_one_line_whose_fields_parse_back() {
    let fields = vec![text("a\nERROR forged b=c", "v"), text("x stack", "y")];

    let line: String = file_fields(Origin::Guest, &fields)
        .iter()
        .map(|(key, value)| format!(" {key}={value}"))
        .collect();

    assert!(!line.contains('\n'));
    assert!(!line.contains(" stack="), "{line}");
    assert_eq!(line.matches('=').count(), 2, "{line}");
}

// ---- threads ---------------------------------------------------

fn thread(kind: ThreadKind, id: &str) -> ThreadKey {
    ThreadKey::new(kind, id)
}

#[test]
fn a_record_in_no_thread_has_no_thread_field() {
    assert_eq!(file_threads(&[]), None);
}

#[test]
fn the_threads_are_one_comma_separated_field_in_their_order() {
    let threads = [
        thread(ThreadKind::Request, "12"),
        thread(ThreadKind::Session, "3"),
    ];

    assert_eq!(
        file_threads(&threads),
        Some(kv("thread", "request:12,session:3"))
    );
    assert_eq!(
        file_threads(&threads[..1]),
        Some(kv("thread", "request:12"))
    );
}

#[test]
fn the_text_rule_applies_to_the_ids_of_the_threads() {
    let threads = [thread(ThreadKind::Install, "a b\nERROR forged")];

    let (key, value) = file_threads(&threads).expect("a field");

    assert_eq!(key, "thread");
    assert!(!value.contains('\n'), "{value}");
    assert!(value.starts_with('"') && value.ends_with('"'), "{value}");
}

#[test]
fn an_id_with_an_equals_sign_is_quoted_like_a_field_value() {
    let threads = [thread(ThreadKind::Install, "a=b")];

    assert_eq!(
        file_threads(&threads),
        Some(kv("thread", "\"install:a=b\""))
    );
}

#[test]
fn a_gadget_cannot_name_a_field_thread() {
    let guest = file_fields(Origin::Guest, &[text("thread", "request:1")]);
    let host = file_fields(Origin::Host, &[text("thread", "left over")]);

    assert_eq!(guest[0].0, "thread_");
    assert_eq!(host[0].0, "thread", "the host's own keys are its own");
}
