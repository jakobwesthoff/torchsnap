// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The matcher filter a gadget runs over its own lists: it matches each
//! item's title, subtitle and keywords against the query, orders the
//! matches by score inside each section and computes the highlights. A
//! view calls it on `query-changed` and builds its list from what it
//! keeps.
//!
//! It uses `nucleo-matcher` with the configuration core's catalog search
//! uses, so a list filtered here ranks like the result list.

use std::ops::Range;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use unicode_segmentation::UnicodeSegmentation;

use crate::item::{Item, Scored};

/// What a filtered list shows: the sections that kept an item, in their
/// order, each with its matching items best first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filtered {
    pub sections: Vec<FilteredSection>,
    no_matches: bool,
}

impl Filtered {
    /// Whether a query left nothing of a list that had items, so a view
    /// can say "No matches" rather than show the empty state of a list that
    /// is empty before filtering.
    pub fn no_matches(&self) -> bool {
        self.no_matches
    }
}

/// One section of a filtered list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilteredSection {
    /// The section's position among the sections the gadget sent.
    pub section: usize,
    pub items: Vec<FilteredItem>,
}

/// One item that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilteredItem {
    /// The item's position in the list the gadget sent.
    pub index: usize,
    /// UTF-16 offsets into the title the item's fields gave, ascending, as
    /// a text's highlights count them.
    pub title_highlights: Vec<u32>,
    /// UTF-16 offsets into the subtitle the item's fields gave, ascending.
    pub subtitle_highlights: Vec<u32>,
}

/// What the matcher reads of one item: the title, subtitle and keywords
/// the view shows, so the highlights point into the shown text, such as a
/// `Line` after `Line::sanitized`.
#[derive(Debug, Clone, Copy)]
pub struct Fields<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub keywords: &'a [String],
}

/// An item the matcher can read. `None` stands for an item that never
/// matches.
pub trait MatchFields {
    fn match_fields(&self) -> Option<Fields<'_>>;
}

/// Filter the `items` of a list or grid without sections by `query`, as
/// [`filter_items`] does with one section over all of them.
pub fn filter_list<T: MatchFields>(items: &[T], query: &str) -> Filtered {
    filter_items(std::slice::from_ref(&(0..items.len())), items, query)
}

/// Filter `items` by `query`. `sections` gives each section's range of
/// item indices, in order; a list without sections calls [`filter_list`].
/// A query of only spaces counts as empty and shows every item in the
/// gadget's order without highlights.
pub fn filter_items<T: MatchFields>(
    sections: &[Range<usize>],
    items: &[T],
    query: &str,
) -> Filtered {
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    if pattern.atoms.is_empty() {
        return Filtered {
            sections: sections
                .iter()
                .enumerate()
                .map(|(section, range)| FilteredSection {
                    section,
                    items: range.clone().map(unhighlighted).collect(),
                })
                .collect(),
            no_matches: false,
        };
    }

    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let mut scratch = Scratch::default();

    let mut kept = Vec::new();
    for (section, range) in sections.iter().enumerate() {
        let mut matches: Vec<(u32, FilteredItem)> = range
            .clone()
            .filter_map(|index| {
                let fields = items.get(index)?.match_fields()?;
                scratch
                    .score(
                        &pattern,
                        &mut matcher,
                        fields.title,
                        fields.subtitle,
                        fields.keywords,
                    )
                    .map(|(score, title_chars, subtitle_chars)| {
                        let item = FilteredItem {
                            index,
                            title_highlights: crate::highlight::chars(fields.title, &title_chars),
                            subtitle_highlights: fields
                                .subtitle
                                .map(|subtitle| crate::highlight::chars(subtitle, &subtitle_chars))
                                .unwrap_or_default(),
                        };
                        (score, item)
                    })
            })
            .collect();
        if matches.is_empty() {
            continue;
        }
        // A stable sort, so items of equal score keep the gadget's order.
        matches.sort_by(|(a, _), (b, _)| b.cmp(a));
        kept.push(FilteredSection {
            section,
            items: matches.into_iter().map(|(_, item)| item).collect(),
        });
    }
    Filtered {
        no_matches: kept.is_empty() && !items.is_empty(),
        sections: kept,
    }
}

/// Rank a search's `rows` by `query` with the matcher the host's catalog
/// and its list filter use: each row's title, subtitle and keywords as
/// [`filter_items`] reads them, the best match first, scores on the scale
/// of the catalog's, so the rows sort among the catalog's results as they
/// would among its own. Rows that do not match are dropped; their title
/// and subtitle highlights are set. A blank query keeps every row in the
/// order given, with a score of 0 and no highlights.
///
/// It is meant for the rows a gadget returns: each candidate is a whole
/// [`Item`], its texts cleaned when it is built. Matching over a whole
/// catalogue goes through the borrowed [`Fields`] of [`filter_items`] and
/// [`MatchFields`] or through an index, and builds items only for the rows
/// it returns.
pub fn rank<M>(query: &str, rows: impl IntoIterator<Item = Item<M>>) -> Vec<Scored<M>> {
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    if pattern.atoms.is_empty() {
        return rows.into_iter().map(|row| row.scored(0)).collect();
    }
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let mut scratch = Scratch::default();

    let mut ranked: Vec<Scored<M>> = rows
        .into_iter()
        .filter_map(|row| {
            // A row's texts are `Line`s, cleaned and cut as the host shows
            // them when the row was built, so the matcher reads them as
            // they are and its highlights point into the shown title and
            // subtitle.
            let (score, title_chars, subtitle_chars) = scratch.score(
                &pattern,
                &mut matcher,
                row.title_text(),
                row.subtitle_text(),
                row.keyword_list(),
            )?;
            let title = crate::highlight::chars(row.title_text(), &title_chars);
            let subtitle = row
                .subtitle_text()
                .map(|subtitle| crate::highlight::chars(subtitle, &subtitle_chars))
                .unwrap_or_default();
            Some(
                row.title_highlights(title)
                    .subtitle_highlights(subtitle)
                    .scored(score),
            )
        })
        .collect();
    // A stable sort, so rows of equal score keep the gadget's order.
    ranked.sort_by_key(|row| std::cmp::Reverse(row.score));
    ranked
}

fn unhighlighted(index: usize) -> FilteredItem {
    FilteredItem {
        index,
        title_highlights: Vec::new(),
        subtitle_highlights: Vec::new(),
    }
}

/// Buffers the matcher fills, kept across the items of one call.
#[derive(Default)]
struct Scratch {
    chars: Vec<char>,
    indices: Vec<u32>,
}

impl Scratch {
    /// The item's score and its title and subtitle highlights, or `None`
    /// when it does not match. The title and the subtitle are matched on
    /// their own, so their highlights are exact. An item where neither
    /// holds every word of the query is matched once more against title,
    /// subtitle and keywords together, so the words may fall into
    /// different fields; that match has no highlights, since its offsets
    /// point into the joined text. The keywords are a list's `String`s or a
    /// row's `Line`s.
    fn score(
        &mut self,
        pattern: &Pattern,
        matcher: &mut Matcher,
        title: &str,
        subtitle: Option<&str>,
        keywords: &[impl AsRef<str>],
    ) -> Option<(u32, Vec<u32>, Vec<u32>)> {
        let title_match = self.field(pattern, matcher, title);
        let subtitle_match = subtitle.and_then(|subtitle| self.field(pattern, matcher, subtitle));
        let best = title_match
            .iter()
            .chain(&subtitle_match)
            .map(|(score, _)| *score)
            .max();
        if let Some(score) = best {
            let highlights =
                |field: Option<(u32, Vec<u32>)>| field.map(|(_, h)| h).unwrap_or_default();
            return Some((score, highlights(title_match), highlights(subtitle_match)));
        }

        let mut joined = title.to_owned();
        for text in subtitle
            .into_iter()
            .chain(keywords.iter().map(AsRef::as_ref))
        {
            joined.push(' ');
            joined.push_str(text);
        }
        let haystack = Utf32Str::new(&joined, &mut self.chars);
        pattern
            .score(haystack, matcher)
            .map(|score| (score, Vec::new(), Vec::new()))
    }

    /// The score of one field and the char indices it matched at.
    fn field(
        &mut self,
        pattern: &Pattern,
        matcher: &mut Matcher,
        text: &str,
    ) -> Option<(u32, Vec<u32>)> {
        self.indices.clear();
        let haystack = Utf32Str::new(text, &mut self.chars);
        let score = pattern.indices(haystack, matcher, &mut self.indices)?;
        self.indices.sort_unstable();
        self.indices.dedup();
        let by_bytes = matches!(haystack, Utf32Str::Ascii(_));
        let highlights = matched_chars(text, &self.indices, by_bytes);
        Some((score, highlights))
    }
}

/// The chars of every grapheme the matcher's `indices` point into, so a
/// letter with combining marks lights up whole. The matcher reads a text
/// one char per grapheme, so its indices count graphemes, except when every
/// grapheme starts with an ASCII char (the text is ASCII, or holds only
/// letters with combining marks): then it reads the bytes and its indices
/// are byte offsets.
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
