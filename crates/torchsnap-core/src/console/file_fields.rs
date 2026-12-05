// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the fields and the duration of a record are written into the log
//! file (ADR 0101): the console shows them, so the file does too, through
//! the text rule of [`file_text`](super::file_text()).

use std::time::Duration;

use super::file_text::file_text;
use super::record::{
    MAX_FIELDS, MAX_KEY_BYTES, MAX_TEXT_VALUE_BYTES, Origin, Value, format_duration,
};

/// The keys whose value the file never shows. A search query, a command
/// and the arguments of a command hold what a person typed; the key stays
/// so a reader sees that a value was there. Only the value under the key is
/// replaced: a value nested in another one (a text that holds a command,
/// a list that holds an argument) is written as it is.
pub const HIDDEN_FIELDS: [&str; 3] = ["query", "command", "argv"];

/// What the file shows instead of a hidden value.
pub const HIDDEN_VALUE: &str = "<hidden>";

/// The longest value of a field in the file.
pub const FILE_FIELD_BYTES: usize = MAX_TEXT_VALUE_BYTES;

/// The longest `trap` value of a host record: a backtrace of the gadget.
pub const TRAP_FIELD_BYTES: usize = 4 * 1024;

/// Whether the file hides the value of a field with this key.
pub(super) fn is_hidden(key: &str) -> bool {
    HIDDEN_FIELDS.contains(&file_key(key).to_ascii_lowercase().as_str())
}

/// The longest value of the field `key` of a record written by `origin`.
/// Only the host's own trap report is long: a gadget that names a field
/// `trap` gets the cap of every other gadget field.
pub(super) fn field_cap(origin: Origin, key: &str) -> usize {
    if origin == Origin::Host && key == "trap" {
        TRAP_FIELD_BYTES
    } else {
        FILE_FIELD_BYTES
    }
}

/// The words a line uses for its own parts. A gadget's key with one of them
/// would forge a duration or a stack, so a trailing `_` tells them apart.
fn reserved(origin: Origin, key: String) -> String {
    let lower = key.to_ascii_lowercase();
    if origin == Origin::Guest && matches!(lower.as_str(), "stack" | "duration") {
        format!("{key}_")
    } else {
        key
    }
}

/// A field key as the file writes it: at most [`MAX_KEY_BYTES`] of letters,
/// digits, `_`, `.` and `-`, everything else turned into `_`. A key a
/// gadget chose could otherwise hold a line break, a space or an `=` and
/// forge a second record or a `stack=` suffix.
pub fn file_key(key: &str) -> String {
    let cleaned: String = key
        .chars()
        .take(MAX_KEY_BYTES)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "_".to_owned()
    } else {
        cleaned
    }
}

/// A duration as the file writes it: `12.4ms`, `850us`, `3.21s`.
pub fn file_duration(duration: Duration) -> String {
    format_duration(duration).replace(' ', "")
}

/// A value with a space, a quote or an `=` is quoted, so a reader that
/// splits on spaces and on the first `=` of a pair still gets the pair.
/// Backslashes are escaped already by [`file_text`].
fn quoted(text: String) -> String {
    if text.is_empty() || text.contains([' ', '"', '=']) {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        text
    }
}

/// The fields of one record as `(key, value)` pairs ready for the line:
/// the first [`MAX_FIELDS`], as the console keeps them. Every value goes
/// through [`file_text`], and the value of a hidden key is replaced.
pub fn file_fields(origin: Origin, fields: &[(String, Value)]) -> Vec<(String, String)> {
    fields
        .iter()
        .take(MAX_FIELDS)
        .map(|(key, value)| {
            let key = reserved(origin, file_key(key));
            // The check runs on the cleaned key, so what a reader sees as
            // `query=` is always hidden.
            if is_hidden(&key) {
                return (key, HIDDEN_VALUE.to_owned());
            }
            let cap = field_cap(origin, &key);
            let text = match value {
                Value::Duration(duration) => file_duration(*duration),
                Value::Text(text) => quoted(file_text(text, cap)),
                other => quoted(file_text(&other.to_string(), cap)),
            };
            (key, text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn query_command_and_argv_are_hidden_for_host_and_gadget_alike() {
        for origin in [Origin::Host, Origin::Guest] {
            for key in HIDDEN_FIELDS {
                let fields = vec![text(key, "secret")];
                assert_eq!(
                    file_fields(origin, &fields),
                    [kv(key, HIDDEN_VALUE)],
                    "{origin:?} {key}"
                );
            }
        }
    }

    #[test]
    fn a_hidden_key_is_hidden_in_any_case_and_after_cleaning() {
        let fields = vec![text("QUERY", "secret"), text("Command", "secret")];

        let written = file_fields(Origin::Guest, &fields);

        assert_eq!(written[0], kv("QUERY", HIDDEN_VALUE));
        assert_eq!(written[1], kv("Command", HIDDEN_VALUE));
    }

    #[test]
    fn a_key_that_only_looks_like_a_hidden_one_is_cleaned_and_shown() {
        let fields = vec![text("query ", "typed")];

        assert_eq!(file_fields(Origin::Guest, &fields), [kv("query_", "typed")]);
    }

    #[test]
    fn a_value_is_one_escaped_line_without_url_secrets() {
        let fields = vec![text("note", "a\nb https://u:p@h.invalid/x?key=SECRET#f")];

        let written = file_fields(Origin::Host, &fields);

        assert_eq!(written[0].1, "\"a\\nb https://h.invalid/x\"");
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
            host[0].1.len() <= FILE_FIELD_BYTES + 2,
            "{}",
            host[0].1.len()
        );
        assert!(
            host[1].1.len() > FILE_FIELD_BYTES + 2 && host[1].1.len() <= TRAP_FIELD_BYTES + 2,
            "{}",
            host[1].1.len()
        );
    }

    #[test]
    fn a_gadget_field_named_trap_gets_the_gadget_cap() {
        let fields = vec![text("trap", &"x".repeat(10_000))];

        let guest = file_fields(Origin::Guest, &fields);

        assert!(
            guest[0].1.len() <= FILE_FIELD_BYTES + 2,
            "{}",
            guest[0].1.len()
        );
    }

    #[test]
    fn at_most_sixteen_fields_are_written_and_a_long_key_is_cut() {
        let fields: Vec<_> = (0..40).map(|n| text(&format!("k{n}"), "v")).collect();

        assert_eq!(file_fields(Origin::Host, &fields).len(), MAX_FIELDS);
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
}
