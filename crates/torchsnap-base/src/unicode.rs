// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Grapheme ↔ UTF-16 Position Types
//
// Nucleo produces match indices in grapheme-cluster space (one
// index per user-perceived character). JavaScript indexes
// strings by UTF-16 code units (`text[i]`, `.length`). For
// ASCII the two are identical, but multi-codepoint grapheme
// clusters (emoji, flag sequences, combining marks) cause them
// to diverge.
//
// These newtypes make the distinction explicit at the type
// level: `ScoredEntry` only accepts `Utf16Positions`, forcing
// every call site to go through the conversion.
// =========================================================

use serde::Serialize;
use unicode_segmentation::UnicodeSegmentation;

/// Match positions in grapheme-cluster index space, as produced
/// by nucleo's `Pattern::indices`. Not serializable — must be
/// converted to [`Utf16Positions`] before use in `ScoredEntry`.
#[derive(Debug, Clone)]
pub struct GraphemePositions(pub Vec<u32>);

impl GraphemePositions {
    /// Idiomatic empty-value constructor, mirroring `Vec::new` /
    /// `String::new`. Kept as public API surface even without internal
    /// callers.
    #[allow(dead_code)]
    pub fn empty() -> Self {
        Self(Vec::new())
    }

    /// Convert grapheme-cluster indices to UTF-16 code unit offsets
    /// in the string indexing of JavaScript, which the Tauri launcher
    /// highlighted with.
    ///
    /// Each matched grapheme expands to every code unit it spans, so
    /// a highlight never splits a surrogate pair or detaches a
    /// combining mark. Indices past the last grapheme are dropped.
    ///
    /// For ASCII-only text the indices are identical so we skip the
    /// conversion entirely.
    pub fn into_utf16(self, text: &str) -> Utf16Positions {
        let indices = self.0;
        if indices.is_empty() || text.is_ascii() {
            return Utf16Positions(indices);
        }

        // Build a lookup table: grapheme cluster index → UTF-16 code
        // unit range. We walk the string's grapheme clusters and
        // accumulate the UTF-16 length of each one.
        let cluster_ranges: Vec<std::ops::Range<u32>> = text
            .graphemes(true)
            .scan(0u32, |offset, grapheme| {
                let start = *offset;
                *offset += grapheme.encode_utf16().count() as u32;
                Some(start..*offset)
            })
            .collect();

        let utf16_positions = indices
            .iter()
            .filter_map(|&pos| cluster_ranges.get(pos as usize).cloned())
            .flatten()
            .collect();

        Utf16Positions(utf16_positions)
    }
}

/// Match positions in UTF-16 code unit space, matching JavaScript's
/// string indexing model. This is the only position type that
/// `ScoredEntry` accepts.
#[derive(Debug, Clone, Serialize)]
pub struct Utf16Positions(pub Vec<u32>);

impl Utf16Positions {
    pub fn empty() -> Self {
        Self(Vec::new())
    }

    /// Convenience constructor that converts grapheme-cluster indices
    /// to UTF-16 offsets in one step, without requiring an intermediate
    /// `GraphemePositions` binding at the call site.
    pub fn from_graphemes(positions: Vec<u32>, text: &str) -> Self {
        GraphemePositions(positions).into_utf16(text)
    }

    /// Compute UTF-16 highlight positions for occurrences of a
    /// substring within a text.
    ///
    /// When `all` is `false`, only the first occurrence is
    /// highlighted. When `true`, every non-overlapping occurrence
    /// is highlighted.
    ///
    /// Returns an empty `Utf16Positions` if the substring is not
    /// found.
    // Sibling constructor to `empty` and `from_graphemes` above, both of
    // which gadget_host and entry_store use for grapheme-index-based
    // highlighting; this substring-based form is exercised only by this
    // module's tests.
    #[allow(dead_code)]
    pub fn from_substring(text: &str, substring: &str, all: bool) -> Self {
        if substring.is_empty() {
            return Self::empty();
        }

        // Pre-compute the UTF-16 offset of every byte position that
        // falls on a char boundary. This lets us map any byte-based
        // match index to its UTF-16 offset with a single lookup.
        let byte_into_utf16: Vec<u32> = {
            let mut table = Vec::with_capacity(text.len() + 1);
            let mut utf16_offset = 0u32;
            for ch in text.chars() {
                // Every byte of this char maps to the same UTF-16 start.
                for _ in 0..ch.len_utf8() {
                    table.push(utf16_offset);
                }
                utf16_offset += ch.len_utf16() as u32;
            }
            // Sentinel for end-of-string.
            table.push(utf16_offset);
            table
        };

        let mut positions = Vec::new();
        let mut search_start = 0;

        while let Some(byte_start) = text[search_start..].find(substring) {
            let byte_start = search_start + byte_start;
            let byte_end = byte_start + substring.len();

            let utf16_start = byte_into_utf16[byte_start];
            let utf16_end = byte_into_utf16[byte_end];
            for pos in utf16_start..utf16_end {
                positions.push(pos);
            }

            if !all {
                break;
            }
            search_start = byte_end;
        }

        Self(positions)
    }
}

/// The char index of every UTF-16 offset of `utf16_offsets` that starts a
/// char of `text`, in ascending order. An offset inside a surrogate pair
/// or past the end names no char and is dropped.
pub fn utf16_to_char_indices(text: &str, utf16_offsets: &[u32]) -> Vec<usize> {
    let mut offsets = utf16_offsets.to_vec();
    offsets.sort_unstable();
    let mut wanted = offsets.into_iter().peekable();
    let mut indices = Vec::new();
    let mut utf16 = 0u32;
    for (index, ch) in text.chars().enumerate() {
        while wanted.peek().is_some_and(|offset| *offset < utf16) {
            wanted.next();
        }
        if wanted.peek() == Some(&utf16) {
            indices.push(index);
            wanted.next();
        }
        utf16 += ch.len_utf16() as u32;
    }
    indices
}

#[cfg(test)]
#[path = "unicode_tests.rs"]
mod tests;
