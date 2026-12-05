// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Highlighting the characters of a text that a search matched.

use std::ops::Range;

use gpui::HighlightStyle;

/// Turns matched char positions into the sorted, merged byte ranges
/// `StyledText::with_highlights` expects. Positions past the end are
/// ignored.
pub fn highlight_ranges(
    text: &str,
    char_positions: &[usize],
    style: HighlightStyle,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut positions = char_positions.to_vec();
    positions.sort_unstable();
    positions.dedup();
    let byte_offsets: Vec<usize> = text.char_indices().map(|(offset, _)| offset).collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for position in positions {
        let Some(&start) = byte_offsets.get(position) else {
            continue;
        };
        let end = byte_offsets
            .get(position + 1)
            .copied()
            .unwrap_or(text.len());
        match ranges.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => ranges.push(start..end),
        }
    }
    ranges.into_iter().map(|range| (range, style)).collect()
}

#[cfg(test)]
#[path = "highlight_tests.rs"]
mod tests;
