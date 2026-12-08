// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Highlights as the wire counts them: UTF-16 offsets into the text the
//! host shows, one per unit of each highlighted char, strictly ascending.
//! A gadget that finds the matched chars or bytes itself turns them into
//! offsets here; [`Matcher::highlights`](crate::ui::Matcher::highlights)
//! and the host's catalog compute them for the texts they match.

use std::ops::Range;

/// The offsets of the chars at `char_indices` in `text`. An index past
/// the end of the text is ignored.
pub fn chars(text: &str, char_indices: &[u32]) -> Vec<u32> {
    let mut wanted = char_indices.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    let mut wanted = wanted.into_iter().peekable();
    let mut offsets = Vec::new();
    let mut unit = 0u32;
    for (index, c) in text.chars().enumerate() {
        let width = c.len_utf16() as u32;
        if wanted.next_if_eq(&(index as u32)).is_some() {
            offsets.extend(unit..unit + width);
        }
        unit += width;
    }
    offsets
}

/// The offsets of the chars that start inside `bytes`, a byte range of
/// `text` such as `str::find` gives.
pub fn range(text: &str, bytes: Range<usize>) -> Vec<u32> {
    let mut offsets = Vec::new();
    let mut unit = 0u32;
    for (start, c) in text.char_indices() {
        let width = c.len_utf16() as u32;
        if bytes.contains(&start) {
            offsets.extend(unit..unit + width);
        }
        unit += width;
    }
    offsets
}
