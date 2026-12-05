// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cleaning every gadget string passes before it is checked, drawn
//! or read out.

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
pub const LINE_GRAPHEMES: usize = 256;

/// A line of text as the validator cleans it: cleaned, and cut at the
/// host's grapheme limit of a line.
pub fn clean_line(raw: &str) -> String {
    let cleaned = clean_text(raw);
    cut_graphemes(&cleaned, LINE_GRAPHEMES).unwrap_or(cleaned)
}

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
