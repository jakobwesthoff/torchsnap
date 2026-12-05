// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The text rule of the log file (ADR 0040, amended by ADR 0040): every
//! piece of a file line that a gadget can influence goes through
//! [`file_text`], so one record stays one line and one record cannot take
//! more than its share of the file. The text itself is written as it is,
//! URLs included.

use super::record::cut_middle;

/// The longest raw text that is escaped. Escaping can grow a byte to
/// eight, so this bounds the transient buffer at 512 KiB.
pub const MAX_FILE_PRECUT_BYTES: usize = 64 * 1024;

/// The text of one piece of a file line: cut to [`MAX_FILE_PRECUT_BYTES`],
/// escaped to a single line and cut to `max` bytes.
pub fn file_text(text: &str, max: usize) -> String {
    cut_middle(escape(&precut(text)), max)
}

/// Keeps the head and the tail of a text longer than
/// [`MAX_FILE_PRECUT_BYTES`], so escaping never works on more.
fn precut(text: &str) -> String {
    if text.len() <= MAX_FILE_PRECUT_BYTES {
        return text.to_owned();
    }
    let half = MAX_FILE_PRECUT_BYTES / 2;
    let mut head_end = half;
    while !text.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = text.len() - half;
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    format!("{} \u{2026} {}", &text[..head_end], &text[tail_start..])
}

/// Characters of the Unicode format category that viewers act on, and
/// the line separators. `char::is_control` covers the rest.
fn is_invisible(c: char) -> bool {
    matches!(
        u32::from(c),
        0xAD | 0x61C | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF
    )
}

/// One line, and a mapping that can be read back: the backslash is
/// escaped too, so a typed `\n` differs from an escaped newline.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || is_invisible(c) => {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "file_text_tests.rs"]
mod tests;
