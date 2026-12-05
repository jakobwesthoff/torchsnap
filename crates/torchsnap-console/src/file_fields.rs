// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the fields and the duration of a record are written into the log
//! file (ADR 0087): the console shows them, so the file does too, through
//! the text rule of [`file_text`](super::file_text()).

use std::time::Duration;

use super::file_text::file_text;
use super::record::{MAX_KEY_BYTES, MAX_TEXT_VALUE_BYTES, Origin, Value, format_duration};
use super::thread::ThreadKey;

/// The longest value of a field in the file.
pub const MAX_FILE_FIELD_BYTES: usize = MAX_TEXT_VALUE_BYTES;

/// The longest `trap` value of a host record: a backtrace of the gadget.
pub const MAX_TRAP_FIELD_BYTES: usize = 4 * 1024;

/// The longest value of the field `key` of a record written by `origin`.
/// Only the host's own trap report is long: a gadget that names a field
/// `trap` gets the cap of every other gadget field.
pub(super) fn field_cap(origin: Origin, key: &str) -> usize {
    if origin == Origin::Host && key == "trap" {
        MAX_TRAP_FIELD_BYTES
    } else {
        MAX_FILE_FIELD_BYTES
    }
}

/// The key of the field that carries a record's threads on a line.
const THREAD_FILE_KEY: &str = "thread";

/// The words a line uses for its own parts. A gadget's key with one of them
/// would forge a duration, a stack or a thread, so a trailing `_` tells them
/// apart.
fn reserved(origin: Origin, key: String) -> String {
    let lower = key.to_ascii_lowercase();
    if origin == Origin::Guest && matches!(lower.as_str(), "stack" | "duration" | THREAD_FILE_KEY) {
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
/// all of them, as the console shows them. Every value goes through
/// [`file_text`].
pub fn file_fields(origin: Origin, fields: &[(String, Value)]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(key, value)| {
            let key = reserved(origin, file_key(key));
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

/// The field a record's threads make on a line: `thread` and the keys as
/// `kind:id`, comma-separated, through the text rule like any other value.
/// `None` for a record in no thread.
pub fn file_threads(threads: &[ThreadKey]) -> Option<(String, String)> {
    if threads.is_empty() {
        return None;
    }
    let keys: Vec<String> = threads.iter().map(ToString::to_string).collect();
    let text = quoted(file_text(&keys.join(","), MAX_FILE_FIELD_BYTES));
    Some((THREAD_FILE_KEY.to_owned(), text))
}

#[cfg(test)]
#[path = "file_fields_tests.rs"]
mod tests;
