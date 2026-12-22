// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parser of the Ding word list.
//!
//! A line of the file is `German :: English`. Both sides hold the same
//! number of parts, separated by ` | `: the headword first, then forms,
//! compounds, phrases and example sentences. A part holds synonyms
//! separated by `;`. A synonym is text with markup:
//!
//! - `{...}` grammar, such as `{f}`, `{vt}` or the irregular forms
//!   `{ran; run}`
//! - `[...]` labels: region, register, subject
//! - `(...)` a comment
//! - `<...>` alternative spellings, kept for searching
//! - `/.../` an abbreviation or symbol, such as `/NBCRV/` or `/(/`
//!
//! Markup nests, and ` | ` and `;` separate only outside of it, so the
//! `;` of `{ran; run}` stays. The scan finds the markup of a text once:
//! abbreviations first, since `/(/` holds a bracket that opens nothing,
//! then the brackets that have a partner. A bracket without a partner is
//! text, which is how a handful of lines of the file use brackets as
//! characters.

use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};

// =========================================================
// Lines out of a stream of bytes
// =========================================================

/// A line that is not valid UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUtf8;

/// Cuts a stream of bytes into lines. The stream arrives in chunks that
/// end anywhere: inside a line, inside a multi-byte character, or exactly
/// at a newline. The splitter keeps the tail after the last newline until
/// the next chunk completes it, and decodes each complete line on its own.
#[derive(Debug, Default)]
pub struct LineSplitter {
    buffer: Vec<u8>,
    consumed: usize,
}

impl LineSplitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the next chunk of the stream.
    pub fn feed(&mut self, bytes: &[u8]) {
        // Only the unfinished tail stays, so the buffer never grows past
        // one chunk and one line.
        self.buffer.drain(..self.consumed);
        self.consumed = 0;
        self.buffer.extend_from_slice(bytes);
    }

    /// The next complete line without its line break, or `None` when the
    /// buffer holds only the start of one.
    pub fn next_line(&mut self) -> Option<Result<String, InvalidUtf8>> {
        let pending = &self.buffer[self.consumed..];
        let newline = pending.iter().position(|&byte| byte == b'\n')?;
        let line = decode(&pending[..newline]);
        self.consumed += newline + 1;
        Some(line)
    }

    /// The last line of a stream that does not end in a newline, once.
    pub fn finish(&mut self) -> Option<Result<String, InvalidUtf8>> {
        let tail = &self.buffer[self.consumed..];
        if tail.is_empty() {
            return None;
        }
        let line = decode(tail);
        self.buffer.clear();
        self.consumed = 0;
        Some(line)
    }

    /// How many bytes wait for a line break.
    #[cfg(test)]
    pub fn buffered(&self) -> usize {
        self.buffer.len() - self.consumed
    }
}

fn decode(bytes: &[u8]) -> Result<String, InvalidUtf8> {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    String::from_utf8(bytes.to_vec()).map_err(|_| InvalidUtf8)
}

// =========================================================
// Header
// =========================================================

/// What the `# Stats:` line promises about the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    /// How many parts each side of the file holds in all.
    pub entries: u64,
    /// How many lines of the file are entries.
    pub main: u64,
}

/// The facts the comment lines at the top of the file carry.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub version: Option<String>,
    pub license: Option<String>,
    pub stats: Option<Stats>,
}

impl Header {
    /// Takes the facts of a comment line. Returns whether the line is a
    /// comment at all; every other line is an entry or empty.
    pub fn absorb(&mut self, line: &str) -> bool {
        let Some(comment) = line.strip_prefix('#') else {
            return false;
        };
        let comment = comment.trim();
        if let Some(version) = comment.strip_prefix("Version:") {
            self.version = Some(version.trim().to_owned());
        } else if let Some(license) = comment.strip_prefix("License:") {
            self.license = Some(license.trim().to_owned());
        } else if let Some(stats) = comment.strip_prefix("Stats:") {
            self.stats = parse_stats(stats);
        }
        true
    }
}

/// `414846 entries (205088 main + 209758 additional, ...)`
fn parse_stats(text: &str) -> Option<Stats> {
    let (entries, rest) = text.trim().split_once(" entries (")?;
    let (main, _) = rest.split_once(" main")?;
    Some(Stats {
        entries: entries.parse().ok()?,
        main: main.parse().ok()?,
    })
}

// =========================================================
// Entry lines
// =========================================================

/// One synonym with its markup taken apart.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Synonym {
    /// The synonym as written, markup included, whitespace collapsed.
    pub text: String,
    /// The words without any markup, which is what a key is made from.
    pub plain: String,
    /// What a reader sees of the synonym: the grammar, the labels and the
    /// alternative spellings are left out, the comments and abbreviations
    /// stay, since those are part of what the entry says.
    pub shown: String,
    /// The insides of the `{...}` groups.
    pub grammar: Vec<String>,
    /// The insides of the `[...]` groups.
    pub labels: Vec<String>,
    /// The insides of the `(...)` groups.
    pub comments: Vec<String>,
    /// The spellings inside `<...>`, one for each comma or semicolon.
    pub alternatives: Vec<String>,
    /// The insides of the `/.../` tokens.
    pub abbreviations: Vec<String>,
}

/// The synonyms between two ` | `.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Part {
    pub synonyms: Vec<Synonym>,
}

/// An entry line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLine {
    pub german: Vec<Part>,
    pub english: Vec<Part>,
}

impl ParsedLine {
    /// The parts of one side, which the other side matches.
    pub fn part_count(&self) -> usize {
        self.german.len()
    }
}

/// Why a line is not an entry. Brackets never make a line malformed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineError {
    /// The line has not exactly one ` :: `.
    SeparatorCount(usize),
    /// The two sides have different numbers of parts.
    PartCounts { german: usize, english: usize },
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SeparatorCount(count) => {
                write!(f, "the line has {count} separators ` :: ` instead of one")
            }
            Self::PartCounts { german, english } => write!(
                f,
                "the sides have {german} and {english} parts, which must be equal"
            ),
        }
    }
}

/// Parses one line of the file that is neither a comment nor empty.
pub fn parse_line(line: &str) -> Result<ParsedLine, LineError> {
    const SEPARATOR: &str = " :: ";
    let separators = line.matches(SEPARATOR).count();
    if separators != 1 {
        return Err(LineError::SeparatorCount(separators));
    }
    let (german, english) = line
        .split_once(SEPARATOR)
        .expect("exactly one separator was counted");
    let (german, english) = (parse_side(german), parse_side(english));
    if german.len() != english.len() {
        return Err(LineError::PartCounts {
            german: german.len(),
            english: english.len(),
        });
    }
    Ok(ParsedLine { german, english })
}

pub fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A side holds one part at least, also when it is empty.
pub fn parse_side(side: &str) -> Vec<Part> {
    let side = collapse_whitespace(side);
    let spans = scan(&side);
    split_outside_markup(&side, &spans, is_part_separator)
        .into_iter()
        .map(|range| parse_part(side[range].trim()))
        .collect()
}

fn parse_part(part: &str) -> Part {
    let spans = scan(part);
    let synonyms = split_outside_markup(part, &spans, |bytes, at| bytes[at] == b';')
        .into_iter()
        .filter_map(|range| parse_synonym(part[range].trim()))
        .collect();
    Part { synonyms }
}

/// A bar with a space on each side, or at the start or the end of the
/// side. The spaces belong to the neighbouring parts, so `a | | b` has an
/// empty part between its bars, and a side that starts with a bar starts
/// with an empty part: the file has lines without a translation of their
/// first part.
fn is_part_separator(bytes: &[u8], at: usize) -> bool {
    bytes[at] == b'|'
        && (at == 0 || bytes[at - 1] == b' ')
        && bytes.get(at + 1).is_none_or(|&next| next == b' ')
}

fn parse_synonym(text: &str) -> Option<Synonym> {
    if text.is_empty() {
        return None;
    }
    let spans = scan(text);
    let mut synonym = Synonym {
        text: text.to_owned(),
        ..Synonym::default()
    };
    let mut plain = String::with_capacity(text.len());
    let mut shown = String::with_capacity(text.len());
    let mut copied = 0;
    for span in &spans {
        plain.push_str(&text[copied..span.range.start]);
        plain.push(' ');
        shown.push_str(&text[copied..span.range.start]);
        shown.push(' ');
        if matches!(span.kind, Markup::Comment | Markup::Abbreviation) {
            shown.push_str(&text[span.range.clone()]);
            shown.push(' ');
        }
        copied = span.range.end;
        let inside = text[span.range.start + 1..span.range.end - 1].trim();
        if inside.is_empty() {
            continue;
        }
        match span.kind {
            Markup::Grammar => synonym.grammar.push(inside.to_owned()),
            Markup::Label => synonym.labels.push(inside.to_owned()),
            Markup::Comment => synonym.comments.push(inside.to_owned()),
            Markup::Alternative => synonym.alternatives.extend(
                inside
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|spelling| !spelling.is_empty())
                    .map(str::to_owned),
            ),
            Markup::Abbreviation => synonym.abbreviations.push(inside.to_owned()),
        }
    }
    plain.push_str(&text[copied..]);
    shown.push_str(&text[copied..]);
    synonym.plain = collapse_whitespace(&plain);
    synonym.shown = collapse_whitespace(&shown);
    Some(synonym)
}

// =========================================================
// The scan for markup
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Markup {
    Grammar,
    Label,
    Comment,
    Alternative,
    Abbreviation,
}

/// A piece of markup with its delimiters, at the top level of the text.
struct Span {
    kind: Markup,
    range: Range<usize>,
}

/// The `/.../` tokens: a slash after a space or at the start, then no
/// space up to a closing slash. Only closing punctuation may follow that
/// slash before the next space, as in `/QM/;`. `/c/o/` is one token and
/// `und/oder`, `a / b` and `/oder` are text.
fn abbreviations(text: &str) -> Vec<Range<usize>> {
    const CLOSING_PUNCTUATION: [char; 6] = [';', ',', ')', ']', '}', '.'];
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let opens = bytes[at] == b'/' && (at == 0 || bytes[at - 1] == b' ');
        if opens {
            let word_end = text[at..].find(' ').map_or(bytes.len(), |gap| at + gap);
            let word = &text[at..word_end];
            let closing = word.rfind('/').filter(|&slash| slash >= 2);
            if let Some(slash) = closing
                && word[slash + 1..]
                    .chars()
                    .all(|c| CLOSING_PUNCTUATION.contains(&c))
            {
                found.push(at..at + slash + 1);
                at = word_end;
                continue;
            }
        }
        at += 1;
    }
    found
}

/// The bracket pairs that have a partner. An opener whose closer never
/// comes stays text, and so does a closer without an opener. A closer
/// takes the nearest opener of its own kind and drops the unclosed
/// openers above it. `<` before a space or a digit is a less-than sign.
fn bracket_pairs(text: &str, skipped: &[Range<usize>]) -> Vec<(Range<usize>, Markup)> {
    let bytes = text.as_bytes();
    let mut open: Vec<(u8, usize)> = Vec::new();
    let mut pairs = Vec::new();
    let mut skipped = skipped.iter().peekable();
    let mut at = 0;
    while at < bytes.len() {
        if let Some(range) = skipped.next_if(|range| range.start == at) {
            at = range.end;
            continue;
        }
        let byte = bytes[at];
        let literal_angle = byte == b'<'
            && bytes
                .get(at + 1)
                .is_none_or(|&next| next == b' ' || next.is_ascii_digit());
        match byte {
            b'(' | b'[' | b'{' => open.push((byte, at)),
            b'<' if !literal_angle => open.push((byte, at)),
            b')' | b']' | b'}' | b'>' => {
                let opener = match byte {
                    b')' => b'(',
                    b']' => b'[',
                    b'}' => b'{',
                    _ => b'<',
                };
                if let Some(position) = open.iter().rposition(|&(kind, _)| kind == opener) {
                    let start = open[position].1;
                    open.truncate(position);
                    let kind = match opener {
                        b'(' => Markup::Comment,
                        b'[' => Markup::Label,
                        b'{' => Markup::Grammar,
                        _ => Markup::Alternative,
                    };
                    pairs.push((start..at + 1, kind));
                }
            }
            _ => {}
        }
        at += 1;
    }
    pairs
}

/// The markup at the top level of `text`, in text order. Markup inside
/// markup belongs to the outer one.
fn scan(text: &str) -> Vec<Span> {
    let tokens = abbreviations(text);
    let mut candidates: Vec<Span> = bracket_pairs(text, &tokens)
        .into_iter()
        .map(|(range, kind)| Span { kind, range })
        .chain(tokens.into_iter().map(|range| Span {
            kind: Markup::Abbreviation,
            range,
        }))
        .collect();
    candidates.sort_by_key(|span| span.range.start);
    let mut top_level: Vec<Span> = Vec::with_capacity(candidates.len());
    let mut covered_until = 0;
    for span in candidates {
        if span.range.start >= covered_until {
            covered_until = span.range.end;
            top_level.push(span);
        }
    }
    top_level
}

/// The pieces of `text` between the separators that lie outside every
/// span. The separator itself is in no piece.
fn split_outside_markup(
    text: &str,
    spans: &[Span],
    is_separator: impl Fn(&[u8], usize) -> bool,
) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut pieces = Vec::new();
    let mut piece_start = 0;
    let mut spans = spans.iter().peekable();
    let mut at = 0;
    while at < bytes.len() {
        if let Some(span) = spans.next_if(|span| span.range.start == at) {
            at = span.range.end;
            continue;
        }
        if is_separator(bytes, at) {
            pieces.push(piece_start..at);
            piece_start = at + 1;
        }
        at += 1;
    }
    pieces.push(piece_start..bytes.len());
    pieces
}

#[cfg(test)]
#[path = "parser_tests.rs"]
mod tests;
