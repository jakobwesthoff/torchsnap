// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cleaning every gadget string passes before it is checked, drawn
//! or read out, and the two text types of a tree's props: [`Line`] and
//! [`Block`].

use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize};
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

/// Combining marks kept in one grapheme cluster.
const MAX_EXTENDERS: usize = 8;

/// Clean a single-line string: all control characters go.
pub fn clean_text(input: &str) -> String {
    clean(input, false)
}

/// Clean block text: like [`clean_text`], but `\n` and `\t` stay.
pub fn clean_block_text(input: &str) -> String {
    clean(input, true)
}

/// Cut `text` to `limit` graphemes, the last of them an ellipsis, or
/// `None` when it fits.
pub fn cut_graphemes(text: &str, limit: usize) -> Option<String> {
    let mut graphemes = text.graphemes(true);
    let kept: Vec<&str> = graphemes.by_ref().take(limit).collect();
    graphemes.next()?;
    // The ellipsis takes the place of the last kept grapheme, so the cut
    // line is exactly `limit` graphemes long.
    let mut cut: String = kept[..limit - 1].concat();
    cut.push('…');
    Some(cut)
}

/// The most graphemes one line of text keeps; a longer line ends in an
/// ellipsis.
pub const MAX_LINE_GRAPHEMES: usize = 256;

/// A line of text as the validator cleans it: cleaned, and cut at the
/// host's grapheme limit of a line.
pub fn clean_line(raw: &str) -> String {
    clean_line_cow(raw).into_owned()
}

/// [`clean_line`] that lends a plain line back instead of copying it, for
/// a caller that cleans many lines and keeps few of them.
pub fn clean_line_cow(raw: &str) -> Cow<'_, str> {
    if is_plain_line(raw) {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(clean_and_cut_line(raw))
}

/// [`clean_line`] for any text, without its shortcut for a plain line.
fn clean_and_cut_line(raw: &str) -> String {
    let cleaned = clean_text(raw);
    cut_graphemes(&cleaned, MAX_LINE_GRAPHEMES).unwrap_or(cleaned)
}

/// Whether `text` is printable ASCII (U+0020 to U+007E) and at most
/// [`MAX_LINE_GRAPHEMES`] bytes long, which makes it a line as it is: the
/// cleaning removes none of these characters, as none is a control, bidi,
/// invisible or tag character or a combining mark, and each is one
/// grapheme of one byte, so the text fits a line. Every text of a row, a
/// view and the host's check of them becomes a line, and for such text a
/// byte scan answers in place of the cleaning's two grapheme walks and
/// their allocations.
fn is_plain_line(text: &str) -> bool {
    text.len() <= MAX_LINE_GRAPHEMES && text.bytes().all(|byte| matches!(byte, b' '..=b'~'))
}

/// The most characters one block of text holds.
pub const MAX_BLOCK_CHARS: usize = 128_000;

/// Cut `text` to `limit` characters, the last of them an ellipsis, or
/// `None` when it fits.
fn cut_chars(text: &str, limit: usize) -> Option<String> {
    text.chars().nth(limit)?;
    let mut cut: String = text.chars().take(limit - 1).collect();
    cut.push('…');
    Some(cut)
}

// =========================================================
// Line and Block
// =========================================================

// A text field of a tree's props holds a `Line` or a `Block`, so a text
// that the host would refuse cannot be built in the first place: `new`
// takes a text that already fits or says why it does not, and
// `sanitized` makes any text fit, for text that comes from data (a
// clipboard entry, a file name). On the wire both are plain strings, and
// reading one checks it like `new`, so a tree with an unfit text fails
// its strict decode with the field's path.

/// Why a text does not fit a [`Line`] or a [`Block`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnfitText {
    /// It holds a character the cleaning removes: a control character
    /// (other than a block's line breaks and tabs), a bidi control or an
    /// invisible character.
    Unclean,
    /// A line longer than [`MAX_LINE_GRAPHEMES`] graphemes.
    LongLine,
    /// A block longer than [`MAX_BLOCK_CHARS`] characters.
    LongBlock,
}

impl fmt::Display for UnfitText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnfitText::Unclean => {
                f.write_str("the text holds control, bidi or invisible characters")
            }
            UnfitText::LongLine => {
                write!(f, "a line is at most {MAX_LINE_GRAPHEMES} graphemes long")
            }
            UnfitText::LongBlock => {
                write!(f, "a block is at most {MAX_BLOCK_CHARS} characters long")
            }
        }
    }
}

impl std::error::Error for UnfitText {}

/// One line of text: a label, a title, an alt text. Clean, and at most
/// [`MAX_LINE_GRAPHEMES`] graphemes long.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize)]
#[serde(transparent)]
pub struct Line(String);

impl Line {
    /// `text` as a line, or why it does not fit one.
    pub fn new(text: impl Into<String>) -> Result<Line, UnfitText> {
        let text = text.into();
        if !is_plain_line(&text) {
            check_line(&text)?;
        }
        Ok(Line(text))
    }

    /// `text` cleaned and, when it is longer than a line, cut to one
    /// ending in an ellipsis.
    pub fn sanitized(text: &str) -> Line {
        Line(clean_line(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

/// [`Line::new`]'s check for any text, without its shortcut for a plain
/// line.
fn check_line(text: &str) -> Result<(), UnfitText> {
    if clean_text(text) != text {
        return Err(UnfitText::Unclean);
    }
    if cut_graphemes(text, MAX_LINE_GRAPHEMES).is_some() {
        return Err(UnfitText::LongLine);
    }
    Ok(())
}

/// A string as a line, cleaned and cut as [`Line::sanitized`] does, so a
/// label can be written as a plain `"Copy"`.
impl From<&str> for Line {
    fn from(text: &str) -> Line {
        Line::sanitized(text)
    }
}

impl From<String> for Line {
    fn from(text: String) -> Line {
        Line::sanitized(&text)
    }
}

/// A text of one or more lines: a paragraph, a markdown source. Clean
/// except for line breaks and tabs, and at most [`MAX_BLOCK_CHARS`]
/// characters long.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize)]
#[serde(transparent)]
pub struct Block(String);

impl Block {
    /// `text` as a block, or why it does not fit one.
    pub fn new(text: impl Into<String>) -> Result<Block, UnfitText> {
        let text = text.into();
        if clean_block_text(&text) != text {
            return Err(UnfitText::Unclean);
        }
        if text.chars().nth(MAX_BLOCK_CHARS).is_some() {
            return Err(UnfitText::LongBlock);
        }
        Ok(Block(text))
    }

    /// `text` cleaned and, when it is longer than a block, cut to one
    /// ending in an ellipsis.
    pub fn sanitized(text: &str) -> Block {
        let cleaned = clean_block_text(text);
        Block(cut_chars(&cleaned, MAX_BLOCK_CHARS).unwrap_or(cleaned))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

/// A line is a block of one line: whatever fits a line fits a block.
impl From<Line> for Block {
    fn from(line: Line) -> Block {
        Block(line.0)
    }
}

/// `Deref`, `AsRef`, `Display` and a comparison with `str` for a text
/// type, so code that reads one treats it as the `str` it holds.
macro_rules! reads_as_str {
    ($text:ident) => {
        impl Deref for $text {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $text {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $text {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl PartialEq<str> for $text {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $text {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }

        impl<'de> Deserialize<'de> for $text {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = String::deserialize(deserializer)?;
                $text::new(text).map_err(serde::de::Error::custom)
            }
        }
    };
}

reads_as_str!(Line);
reads_as_str!(Block);

/// Whether a string shows nothing: after cleaning it has no visible
/// character. ZWNJ, ZWJ and VS16 are kept by the cleaning but are not
/// visible on their own.
pub fn is_blank(input: &str) -> bool {
    clean_block_text(input)
        .chars()
        .all(|c| c.is_whitespace() || is_joiner_or_selector(c))
}

fn is_joiner_or_selector(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}')
}

/// Controls other than the block whitespace the caller keeps.
fn is_control(c: char, keep_block_whitespace: bool) -> bool {
    if keep_block_whitespace && matches!(c, '\n' | '\t') {
        return false;
    }
    c.is_control()
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{61c}'
    )
}

fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200b}' | '\u{2028}' | '\u{2029}' | '\u{2060}'
            ..='\u{2064}'
                | '\u{feff}'
                | '\u{ad}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{3164}'
                | '\u{ffa0}'
    )
}

fn is_tag(c: char) -> bool {
    matches!(c, '\u{e0000}'..='\u{e007f}')
}

/// Characters that can start an emoji sequence a tag run belongs to,
/// such as the black flag of a subdivision flag.
fn is_emoji_base(c: char) -> bool {
    matches!(c, '\u{1f300}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}')
}

fn clean(input: &str, keep_block_whitespace: bool) -> String {
    let mut kept = String::with_capacity(input.len());
    // Whether the last kept character is an emoji base or a tag that
    // continues one, which is where a tag character may stay.
    let mut in_tag_run = false;
    for c in input.chars() {
        if is_control(c, keep_block_whitespace) || is_bidi_control(c) || is_invisible(c) {
            continue;
        }
        if is_tag(c) {
            if !in_tag_run {
                continue;
            }
        } else {
            in_tag_run = is_emoji_base(c);
        }
        kept.push(c);
    }
    limit_extenders(&kept)
}

/// Variation selectors are marks by category and part of an emoji's
/// spelling, so they do not count toward the cap.
fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Keep at most [`MAX_EXTENDERS`] combining marks per grapheme cluster. The
/// cap stops stacked accents that grow a line over its neighbours. Joiners,
/// variation selectors, emoji modifiers and the pictographs a joiner links
/// are not marks, so a cluster of ten code points such as two people with
/// skin tones around a kiss stays whole.
fn limit_extenders(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for cluster in input.graphemes(true) {
        let mut marks = 0;
        for c in cluster.chars() {
            if is_combining_mark(c) && !is_variation_selector(c) {
                marks += 1;
                if marks > MAX_EXTENDERS {
                    continue;
                }
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
