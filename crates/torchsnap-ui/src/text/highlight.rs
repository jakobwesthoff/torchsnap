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
mod tests {
    use super::*;

    /// The byte ranges as `(start, end)` pairs.
    fn ranges(text: &str, positions: &[usize]) -> Vec<(usize, usize)> {
        highlight_ranges(text, positions, HighlightStyle::default())
            .into_iter()
            .map(|(range, _)| (range.start, range.end))
            .collect()
    }

    #[test]
    fn adjacent_positions_merge_into_one_range() {
        assert_eq!(ranges("Safari", &[0, 1, 2]), [(0, 3)]);
        assert_eq!(ranges("Safari", &[0, 2]), [(0, 1), (2, 3)]);
    }

    #[test]
    fn positions_are_chars_and_ranges_are_bytes() {
        // `ü` and `ß` take two bytes each.
        assert_eq!(ranges("Grüße", &[2, 3]), [(2, 6)]);
        assert_eq!(ranges("Grüße", &[4]), [(6, 7)]);
    }

    #[test]
    fn unsorted_duplicate_and_out_of_range_positions_are_tolerated() {
        assert_eq!(ranges("Safari", &[3, 1, 1, 2, 40]), [(1, 4)]);
        assert!(ranges("", &[0]).is_empty());
    }
}
