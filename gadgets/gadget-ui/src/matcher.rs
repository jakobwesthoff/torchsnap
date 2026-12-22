// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's matcher for a gadget's own search: a view's list, a
//! grid, the rows a search answers with.
//!
//! Searching and showing are two steps. [`Matcher::rank`] and
//! [`Matcher::score`] read the caller's texts as they are, borrowed and
//! uncleaned, so a search over thousands of items builds nothing.
//! [`Matcher::highlights`] reads the exact string a row draws (a cleaned
//! `Line`, a `Block`, a shortcode between colons), so its offsets point
//! into what the user sees, and only for the rows that are built.
//!
//! The host's catalog search matches with it too, so a gadget's scores
//! sort among the catalog's results as the catalog's own do.

use std::cmp::Reverse;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use nucleo_matcher::Utf32Str;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use unicode_segmentation::UnicodeSegmentation;

/// The matcher for one query. Make one per query (per keystroke, or per
/// build call of a row source), never one per item: it holds the
/// matcher's buffers, about 135 KB.
///
/// Every method takes `&self`, so one matcher serves the ranking and the
/// highlights of the rows built later, also from a `RowSource`'s build
/// closure, which must be `Send + Sync`. The buffers sit behind a mutex
/// that each call takes for its own matching only.
pub struct Matcher {
    pattern: Pattern,
    scratch: Mutex<Scratch>,
}

/// One item a [`Matcher::rank`] kept: its position in the items given and
/// the score the caller's closure gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hit {
    pub index: usize,
    pub score: u32,
}

/// The buffers a match fills, reused from one call to the next.
struct Scratch {
    nucleo: nucleo_matcher::Matcher,
    chars: Vec<char>,
    indices: Vec<u32>,
    joined: String,
}

impl Matcher {
    /// The matcher for `query`. Words are separated by spaces; `^`, `$`,
    /// `'` and `!` work as in the launcher's search (prefix, suffix,
    /// substring, not). Case is ignored unless the query holds an
    /// upper-case letter, and a plain letter of the query matches its
    /// accented forms.
    pub fn new(query: &str) -> Matcher {
        let mut config = nucleo_matcher::Config::DEFAULT;
        config.prefer_prefix = true;
        Matcher {
            pattern: Pattern::parse(query, CaseMatching::Smart, Normalization::Smart),
            scratch: Mutex::new(Scratch {
                nucleo: nucleo_matcher::Matcher::new(config),
                chars: Vec::new(),
                indices: Vec::new(),
                joined: String::new(),
            }),
        }
    }

    /// Whether the query asks for nothing: it holds no word, only spaces
    /// or a lone `^` or `!`. Every text then scores 0 and lights nothing,
    /// so a view may show its unfiltered state instead.
    pub fn is_blank(&self) -> bool {
        self.pattern.atoms.is_empty()
    }

    /// The `items` that `score` keeps, best first. Items of equal score
    /// keep their order in `items`. `score` is usually a call of
    /// [`Matcher::score`] on the item's texts, to which the caller may
    /// add its own bonus, or `None` for an item that is never shown.
    pub fn rank<T>(&self, items: &[T], mut score: impl FnMut(&T) -> Option<u32>) -> Vec<Hit> {
        let mut hits: Vec<Hit> = items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| score(item).map(|score| Hit { index, score }))
            .collect();
        // `sort_by_key` is stable, which keeps the given order on ties.
        hits.sort_by_key(|hit| Reverse(hit.score));
        hits
    }

    /// The score of an item with these `texts`, or `None` when it does not
    /// match. Each text is matched on its own and the best one wins. The
    /// first text is the item's name: every later text scores one point
    /// below the same match on it, so of two items that match alike, the
    /// one whose name holds the query ranks first. When none holds every
    /// word of the query, the texts joined by spaces are matched once
    /// more, so the words may fall into different texts.
    ///
    /// A negative word (`!word`) is judged per text as well: a text that
    /// lacks it can keep the item although another of its texts holds it.
    /// A blank query scores every item 0.
    pub fn score(&self, texts: &[impl AsRef<str>]) -> Option<u32> {
        if self.is_blank() {
            return Some(0);
        }
        let mut scratch = self.scratch();
        let Scratch {
            nucleo,
            chars,
            joined,
            ..
        } = &mut *scratch;

        let best = texts
            .iter()
            .enumerate()
            .filter_map(|(position, text)| {
                let score = self
                    .pattern
                    .score(Utf32Str::new(text.as_ref(), chars), nucleo)?;
                Some(if position == 0 {
                    score
                } else {
                    score.saturating_sub(1)
                })
            })
            .max();
        // One text joined is the text itself, which did not match.
        if best.is_some() || texts.len() < 2 {
            return best;
        }
        joined.clear();
        for (position, text) in texts.iter().enumerate() {
            if position > 0 {
                joined.push(' ');
            }
            joined.push_str(text.as_ref());
        }
        self.pattern.score(Utf32Str::new(joined, chars), nucleo)
    }

    /// The UTF-16 offsets of the letters the query matches in `shown`,
    /// the exact string a row draws, ascending, as a text's highlights
    /// count them. Empty when `shown` alone does not hold every word, and
    /// for a blank query. A matched letter lights its whole grapheme, so a
    /// letter with combining marks lights up whole.
    pub fn highlights(&self, shown: &str) -> Vec<u32> {
        if self.is_blank() {
            return Vec::new();
        }
        let mut scratch = self.scratch();
        let Scratch {
            nucleo,
            chars,
            indices,
            ..
        } = &mut *scratch;

        indices.clear();
        let haystack = Utf32Str::new(shown, chars);
        if self.pattern.indices(haystack, nucleo, indices).is_none() {
            return Vec::new();
        }
        // Each word of the query adds its own indices, so they overlap
        // and come unsorted.
        indices.sort_unstable();
        indices.dedup();
        let by_bytes = matches!(haystack, Utf32Str::Ascii(_));
        crate::highlight::chars(shown, &matched_chars(shown, indices, by_bytes))
    }

    /// The buffers. A panic in another call leaves them in no state that
    /// matters, as every call clears what it reads.
    fn scratch(&self) -> MutexGuard<'_, Scratch> {
        self.scratch.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for Matcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Matcher")
            .field("pattern", &self.pattern)
            .finish_non_exhaustive()
    }
}

/// The chars of every grapheme the matcher's `indices` point into. The
/// matcher reads a text one char per grapheme, so its indices count
/// graphemes, except when every grapheme starts with an ASCII char (the
/// text is ASCII, or holds only letters with combining marks): then it
/// reads the bytes and its indices are byte offsets.
fn matched_chars(text: &str, indices: &[u32], by_bytes: bool) -> Vec<u32> {
    let mut chars = Vec::with_capacity(indices.len());
    let mut wanted = indices.iter().map(|&index| index as usize).peekable();
    let mut first_char = 0u32;
    for (position, (first_byte, grapheme)) in text.grapheme_indices(true).enumerate() {
        let length = grapheme.chars().count() as u32;
        let covered = if by_bytes {
            first_byte..first_byte + grapheme.len()
        } else {
            position..position + 1
        };
        let mut hit = false;
        while let Some(index) = wanted.next_if(|index| *index < covered.end) {
            hit |= covered.contains(&index);
        }
        if hit {
            chars.extend(first_char..first_char + length);
        }
        first_char += length;
    }
    chars
}
