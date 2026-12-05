// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The text rule of the log file (ADR 0087): every piece of a file line
//! that a gadget can influence goes through [`file_text`], so one record
//! stays one line, a secret in a URL stays out of a file users attach to
//! bug reports, and one record cannot take more than its share of the file.

use std::ops::Range;

use super::record::cut_middle;

/// The longest raw text that is redacted and escaped. Escaping can grow
/// a byte to eight, so this bounds the transient buffer at 512 KiB.
pub const MAX_FILE_PRECUT_BYTES: usize = 64 * 1024;

/// The text of one piece of a file line: cut to [`MAX_FILE_PRECUT_BYTES`],
/// stripped of the userinfo, query and fragment of every URL, escaped to
/// a single line and cut to `max` bytes.
///
/// The cut comes last on purpose: a URL that straddles it would show its
/// query without the scheme that identifies it as one.
pub fn file_text(text: &str, max: usize) -> String {
    let precut = precut(text);
    let redacted = redact_urls(&precut);
    cut_middle(escape(&redacted), max)
}

/// Keeps the head and the tail of a text longer than
/// [`MAX_FILE_PRECUT_BYTES`]. A word that a seam splits loses its piece on
/// that side when the whole word holds a `://`: the scheme of a URL can
/// lie in the dropped middle, and [`redact_urls`] cannot recognise a
/// query without it. A split word without `://` keeps both pieces, so a
/// long text without spaces still shows its start and its end.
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
    if let Some(word) = split_word(text, head_end)
        && text[word.clone()].contains("://")
    {
        head_end = word.start;
    }
    if let Some(word) = split_word(text, tail_start)
        && text[word.clone()].contains("://")
    {
        tail_start = word.end;
    }
    format!("{} \u{2026} {}", &text[..head_end], &text[tail_start..])
}

/// The byte range of the word that the char boundary `at` splits, or
/// `None` when `at` lies at the edge of a word. A word ends where
/// [`ends_url`] ends a URL, so a URL never spans two words.
fn split_word(text: &str, at: usize) -> Option<Range<usize>> {
    let start = text[..at].trim_end_matches(|c| !ends_url(c)).len();
    let end = text[at..].find(ends_url).map_or(text.len(), |i| at + i);
    (start < at && at < end).then_some(start..end)
}

/// Characters that end a URL inside running text.
fn ends_url(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}'
        )
}

/// Drops the userinfo, the query and the fragment of every
/// `scheme://...` in `text`.
fn redact_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let before = &rest[..at];
        let scheme_len = before
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            .count();
        let scheme_start = at - scheme_len;
        let after = &rest[at + 3..];
        let starts_with_letter = rest[scheme_start..at]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic());
        if scheme_len == 0 || !starts_with_letter {
            out.push_str(&rest[..at + 3]);
            rest = after;
            continue;
        }
        let token_end = after.find(ends_url).unwrap_or(after.len());
        let token = &after[..token_end];
        let authority_end = token.find(['/', '?', '#']).unwrap_or(token.len());
        let authority = &token[..authority_end];
        let host = authority
            .rfind('@')
            .map_or(authority, |i| &authority[i + 1..]);
        let tail = &token[authority_end..];
        let path = &tail[..tail.find(['?', '#']).unwrap_or(tail.len())];
        out.push_str(&rest[..at + 3]);
        out.push_str(host);
        out.push_str(path);
        rest = &after[token_end..];
    }
    out.push_str(rest);
    out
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
