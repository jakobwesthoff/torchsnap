// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Folding: the one function that turns a term into the key it is stored
//! under and a typed query into the key it is looked up by.
//!
//! The same code runs on both sides, so a query finds exactly the terms
//! whose keys it equals or starts. A fold has two layers. The character
//! layer lowercases, maps German umlauts and ß to the letters a keyboard
//! without them types, strips other accents and unifies punctuation. The
//! token layer drops words that carry no meaning for lookup: the
//! placeholders of verbs and phrases (`jdn./etw.`, `sth.`), a leading
//! `sich`, a leading `to` and a leading article.
//!
//! The fold of a term also remembers whether the token layer changed it,
//! because "sich freuen" typed in full has to rank as an exact hit for the
//! term "sich freuen" although both fold to "freuen". For highlights, a
//! mapped fold keeps for every byte of the key the byte range of the
//! character it came from, so a match can be shown on the original text.

use std::ops::Range;

/// A term or query after folding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folded {
    /// The key: what is stored for a term and what a query is compared to.
    pub key: String,
    /// The token layer removed something, so the key differs from the
    /// unfiltered fold of the text.
    pub filtered: bool,
    /// For every byte of `key`, the byte range of the source character it
    /// came from. Empty unless the fold was asked to map.
    pub origin: Vec<Range<usize>>,
}

// =========================================================
// Character layer
// =========================================================

/// What the character layer does with a character.
enum Letter {
    /// The character stays as it is.
    Keep,
    Replace(&'static str),
    Drop,
}

fn fold_letter(c: char) -> Letter {
    Letter::Replace(match c {
        'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'ü' | 'ù' | 'ú' | 'û' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' => "g",
        'ĥ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' => "s",
        'ţ' | 'ť' => "t",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        // Typographic apostrophes are one apostrophe, so "one’s" and
        // "one's" are the same key.
        '’' | 'ʼ' | 'ʻ' | '´' => "'",
        '–' | '—' => "-",
        // Quotes, the ellipsis and the symbols of the file's own notation
        // carry no word.
        '…' | '“' | '”' | '„' | '‚' | '‘' | '®' | '⇆' | '→' => {
            return Letter::Drop;
        }
        // Combining marks (a decomposed ä is an a and a mark).
        '\u{0300}'..='\u{036F}' => return Letter::Drop,
        _ => return Letter::Keep,
    })
}

/// The character layer: lowercase, fold, drop, and collapse runs of
/// whitespace to one space. With `origin`, the byte range of the source
/// character is pushed for every byte of the result.
fn fold_characters(text: &str, mut origin: Option<&mut Vec<Range<usize>>>) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut gap: Option<Range<usize>> = None;
    let mut push = |folded: &mut String, piece: &str, source: &Range<usize>| {
        folded.push_str(piece);
        if let Some(origin) = origin.as_deref_mut() {
            origin.extend(std::iter::repeat_n(source.clone(), piece.len()));
        }
    };
    for (start, c) in text.char_indices() {
        let source = start..start + c.len_utf8();
        if c.is_whitespace() {
            if gap.is_none() {
                gap = Some(source);
            }
            continue;
        }
        for lower in c.to_lowercase() {
            let mut buffer = [0_u8; 4];
            let piece: &str = match fold_letter(lower) {
                Letter::Drop => continue,
                Letter::Keep => lower.encode_utf8(&mut buffer),
                Letter::Replace(table) => table,
            };
            // A space is written only once something follows it, so the
            // result never starts or ends with one.
            if let Some(space) = gap.take()
                && !folded.is_empty()
            {
                push(&mut folded, " ", &space);
            }
            push(&mut folded, piece, &source);
        }
    }
    folded
}

// =========================================================
// Token layer
// =========================================================

const PLACEHOLDERS: [&str; 9] = [
    "etw.", "jdn.", "jdm.", "jds.", "jd.", "sth.", "sb.", "sb.'s", "one's",
];
const ARTICLES: [&str; 8] = ["der", "die", "das", "ein", "eine", "a", "an", "the"];

/// A placeholder or a slash combination of placeholders (`jdn./etw.`).
fn is_placeholder(token: &str) -> bool {
    token.split('/').all(|part| PLACEHOLDERS.contains(&part))
}

/// The byte ranges of the tokens of `folded` that survive the token
/// layer. The leading words are only dropped while another word is left,
/// so a term that is only "to" or "the" keeps it.
fn kept_tokens(folded: &str) -> Vec<Range<usize>> {
    let mut tokens: Vec<Range<usize>> = Vec::new();
    let mut offset = 0;
    for token in folded.split(' ') {
        let range = offset..offset + token.len();
        offset = range.end + 1;
        if !is_placeholder(token) {
            tokens.push(range);
        }
    }
    let drop_leading = |tokens: &mut Vec<Range<usize>>, words: &[&str]| {
        if tokens.len() > 1 && words.contains(&&folded[tokens[0].clone()]) {
            tokens.remove(0);
        }
    };
    drop_leading(&mut tokens, &["sich"]);
    drop_leading(&mut tokens, &["to"]);
    drop_leading(&mut tokens, &ARTICLES);
    tokens
}

// =========================================================
// Entry points
// =========================================================

/// The character layer alone: what the text folds to when the token layer
/// is left out. Empty when nothing is left.
pub fn fold_unfiltered(text: &str) -> String {
    fold_characters(text, None)
}

fn fold_with(text: &str, mapped: bool) -> Option<Folded> {
    let mut plain_origin = Vec::new();
    let plain = fold_characters(text, mapped.then_some(&mut plain_origin));
    if plain.is_empty() {
        return None;
    }
    let tokens = kept_tokens(&plain);
    if tokens.is_empty() {
        return None;
    }
    let mut key = String::with_capacity(plain.len());
    let mut origin = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            key.push(' ');
            if mapped {
                origin.push(plain_origin[token.start - 1].clone());
            }
        }
        key.push_str(&plain[token.clone()]);
        if mapped {
            origin.extend_from_slice(&plain_origin[token.clone()]);
        }
    }
    let filtered = key != plain;
    Some(Folded {
        key,
        filtered,
        origin,
    })
}

/// The stored key of a term, or the key a query is looked up by. `None`
/// when nothing is left to look up, such as for a term that is only a
/// placeholder.
pub fn fold(text: &str) -> Option<Folded> {
    fold_with(text, false)
}

/// Like [`fold`], with `origin` filled for highlights.
pub fn fold_mapped(text: &str) -> Option<Folded> {
    fold_with(text, true)
}

impl Folded {
    /// The byte range of the source text that a match on `range` of the
    /// key covers. Needs a mapped fold. A key byte that is part of a
    /// multi-byte replacement (the second `s` of ß) belongs to the whole
    /// source character, so the range never cuts one.
    pub fn source_range(&self, range: Range<usize>) -> Range<usize> {
        assert!(
            range.start < range.end && range.end <= self.origin.len(),
            "the range lies inside the key of a mapped fold"
        );
        self.origin[range.start].start..self.origin[range.end - 1].end
    }
}

/// The range in UTF-16 code units that the byte `range` of `text` covers.
/// The UI's highlights count in UTF-16 units.
pub fn utf16_range(text: &str, range: Range<usize>) -> Range<usize> {
    let units = |part: &str| part.encode_utf16().count();
    let start = units(&text[..range.start]);
    start..start + units(&text[range])
}

#[cfg(test)]
#[path = "fold_tests.rs"]
mod tests;
