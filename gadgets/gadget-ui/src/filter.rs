// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The matcher filter of a list: it matches each item's title, subtitle
//! and keywords against the query, orders the matches by score inside
//! each section and computes the highlights. The host runs it over a list
//! the gadget sent whole; a list too long for that is filtered where it is
//! built, before its window is cut, through the same function.
//!
//! It uses `nucleo-matcher` with the configuration core's catalog search
//! uses, so a list filtered here ranks like the result list.

use std::fmt;
use std::ops::Range;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use unicode_segmentation::UnicodeSegmentation;

use crate::item::{Item, Scored};
use crate::valid::ValidItem;

/// The matcher as a collection holds it once the gadget asked for it.
/// A function pointer that only `filter_matcher` sets: a gadget that never
/// asks for the matcher holds no reference to it, so its build links none
/// of the matcher's code.
#[derive(Clone, Copy)]
pub struct MatcherFilter(MatcherFn);

type MatcherFn = fn(&[Range<usize>], &[MatchText], &str) -> Filtered;

impl MatcherFilter {
    pub(crate) fn new() -> Self {
        Self(filter_items::<MatchText>)
    }

    /// Run the matcher over the cleaned text of a list's items, as
    /// [`filter_items`] does. A collection calls it when it filters itself
    /// before it is windowed.
    pub(crate) fn filter(
        &self,
        sections: &[Range<usize>],
        items: &[MatchText],
        query: &str,
    ) -> Filtered {
        (self.0)(sections, items, query)
    }
}

impl fmt::Debug for MatcherFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MatcherFilter")
    }
}

/// There is one matcher, so any two are equal. Comparing the pointers
/// would depend on how the compiler merged the code.
impl PartialEq for MatcherFilter {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// What a filtered list shows: the sections that kept an item, in their
/// order, each with its matching items best first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filtered {
    pub sections: Vec<FilteredSection>,
    no_matches: bool,
}

impl Filtered {
    /// Whether a query left nothing of a list that had items. The host
    /// then shows its own "No matches" instead of the gadget's empty
    /// state, which stands for a list that is empty before filtering.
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
    /// Char indices into the title, ascending.
    pub title_highlights: Vec<u32>,
    /// Char indices into the subtitle, ascending.
    pub subtitle_highlights: Vec<u32>,
}

/// What the matcher reads of one item: its cleaned title, subtitle and
/// keywords.
#[derive(Debug, Clone, Copy)]
pub struct Fields<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub keywords: &'a [String],
}

/// An item the matcher can read. `None` stands for a place that never
/// matches, such as an inert slot.
pub trait MatchFields {
    fn match_fields(&self) -> Option<Fields<'_>>;
}

impl<I> MatchFields for ValidItem<I> {
    fn match_fields(&self) -> Option<Fields<'_>> {
        Some(Fields {
            title: self.title(),
            subtitle: self.subtitle(),
            keywords: self.keywords(),
        })
    }
}

/// The text the matcher reads of an item: its title, subtitle and
/// keywords as the validator cleans them, so the matcher's highlights
/// point into the text the host shows.
pub(crate) struct MatchText {
    pub(crate) title: String,
    pub(crate) subtitle: Option<String>,
    keywords: Vec<String>,
}

impl MatchText {
    pub(crate) fn of<M>(item: &crate::item::Item<M>) -> Self {
        Self {
            title: crate::validate::clean_line(item.title_text()),
            subtitle: item.subtitle_text().map(crate::validate::clean_line),
            keywords: item
                .keyword_list()
                .iter()
                .map(|k| crate::validate::clean_line(k))
                .collect(),
        }
    }
}

impl MatchFields for MatchText {
    fn match_fields(&self) -> Option<Fields<'_>> {
        Some(Fields {
            title: &self.title,
            subtitle: self.subtitle.as_deref(),
            keywords: &self.keywords,
        })
    }
}

/// Filter `items` by `query`. `sections` gives each section's range of
/// item indices, in order; a list without sections passes one range over
/// all items. A query of only spaces counts as empty and shows every item
/// in the gadget's order without highlights.
pub fn filter_items<T: MatchFields>(
    sections: &[Range<usize>],
    items: &[T],
    query: &str,
) -> Filtered {
    #[cfg(test)]
    MATCHER_RUNS.with(|runs| runs.set(runs.get() + 1));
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
                scratch.score(&pattern, &mut matcher, fields).map(
                    |(score, title_highlights, subtitle_highlights)| {
                        let item = FilteredItem {
                            index,
                            title_highlights,
                            subtitle_highlights,
                        };
                        (score, item)
                    },
                )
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
            // The matcher reads the text the host shows, so its highlights
            // point into the cleaned title and subtitle.
            let text = MatchText::of(&row);
            let fields = text.match_fields()?;
            let (score, title_chars, subtitle_chars) =
                scratch.score(&pattern, &mut matcher, fields)?;
            let title = crate::highlight::chars(&text.title, &title_chars);
            let subtitle = text
                .subtitle
                .as_deref()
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

#[cfg(test)]
thread_local! {
    static MATCHER_RUNS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many lists the matcher ran over on this thread.
#[cfg(test)]
pub(crate) fn matcher_runs() -> u64 {
    MATCHER_RUNS.with(std::cell::Cell::get)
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
    /// point into the joined text.
    fn score(
        &mut self,
        pattern: &Pattern,
        matcher: &mut Matcher,
        item: Fields<'_>,
    ) -> Option<(u32, Vec<u32>, Vec<u32>)> {
        let title = self.field(pattern, matcher, item.title);
        let subtitle = item
            .subtitle
            .and_then(|subtitle| self.field(pattern, matcher, subtitle));
        let best = title.iter().chain(&subtitle).map(|(score, _)| *score).max();
        if let Some(score) = best {
            let highlights =
                |field: Option<(u32, Vec<u32>)>| field.map(|(_, h)| h).unwrap_or_default();
            return Some((score, highlights(title), highlights(subtitle)));
        }

        let mut joined = item.title.to_owned();
        for text in item
            .subtitle
            .into_iter()
            .chain(item.keywords.iter().map(String::as_str))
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
