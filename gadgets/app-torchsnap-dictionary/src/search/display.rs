// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the dictionary shows of an entry, as plain text: the texts of a
//! result row, with the byte range of the match in each, and the parts of
//! the detail of an entry. The view turns these into kit components.
//!
//! A result row is one part of one entry. Its title is the matched side's
//! part, its subtitle the other side's part, so a hit on `laufen` reads
//! "laufen" over "to run" and a hit on `run` the other way round.

use std::ops::Range;

use crate::input::fold::fold_mapped;
use crate::input::parser::{ParsedLine, Part, Synonym, parse_line};
use crate::search::umlaut_variant;

// =========================================================
// Entries
// =========================================================

/// The side of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    German,
    English,
}

impl Side {
    /// The side the `lang` column of the tables names.
    pub fn of_language(language: i64) -> Self {
        if language == 0 {
            Self::German
        } else {
            Self::English
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::German => Self::English,
            Self::English => Self::German,
        }
    }

    /// The marker at the end of a row.
    pub fn marker(self) -> &'static str {
        match self {
            Self::German => "DE",
            Self::English => "EN",
        }
    }
}

/// An entry as the `entry` table holds it, with its line parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub line: i64,
    pub parsed: ParsedLine,
}

impl Entry {
    /// `None` for sides that do not make a line, which no import writes.
    pub fn parse(id: i64, line: i64, german: &str, english: &str) -> Option<Self> {
        let parsed = parse_line(&format!("{german} :: {english}")).ok()?;
        Some(Self { id, line, parsed })
    }

    fn parts(&self, side: Side) -> &[Part] {
        match side {
            Side::German => &self.parsed.german,
            Side::English => &self.parsed.english,
        }
    }
}

/// The text of a part as the reader sees it: its synonyms apart by `; `.
fn shown_text(part: &Part) -> String {
    part.synonyms
        .iter()
        .map(|synonym| synonym.shown.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

fn plain_text(part: &Part) -> String {
    part.synonyms
        .iter()
        .map(|synonym| synonym.plain.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

// =========================================================
// Badges
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeScale {
    Neutral,
    /// A subject such as `econ.` or `med.`.
    Subject,
    /// A register such as `ugs.` or `geh.`.
    Register,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    /// The short form of a row.
    pub label: String,
    /// The long form of the detail.
    pub long: String,
    pub scale: BadgeScale,
}

/// The short and the long name of the grammar marks of the file.
fn grammar_names(code: &str) -> Option<(&'static str, &'static str)> {
    Some(match code {
        "n" => ("neuter", "neuter noun"),
        "f" => ("feminine", "feminine noun"),
        "m" => ("masculine", "masculine noun"),
        "pl" => ("plural", "plural"),
        "adj" => ("adj.", "adjective"),
        "adv" => ("adv.", "adverb"),
        "vt" => ("tr. verb", "transitive verb"),
        "vi" => ("intr. verb", "intransitive verb"),
        "v" => ("verb", "verb"),
        "vr" => ("refl. verb", "reflexive verb"),
        "prp" => ("prep.", "preposition"),
        "conj" => ("conj.", "conjunction"),
        "pron" => ("pron.", "pronoun"),
        "interj" => ("interj.", "interjection"),
        "num" => ("num.", "numeral"),
        "art" => ("article", "article"),
        _ => return None,
    })
}

const REGISTERS: [&str; 14] = [
    "ugs.", "coll.", "geh.", "fig.", "übtr.", "form.", "formal", "vulg.", "slang", "iron.",
    "poet.", "veraltet", "obs.", "humor.",
];

fn label_badge(label: &str) -> Badge {
    let scale = if REGISTERS.contains(&label) {
        BadgeScale::Register
    } else if matches!(
        label,
        "Br." | "Am." | "Ös." | "Schw." | "Dt." | "Aus." | "Austr."
    ) {
        BadgeScale::Neutral
    } else {
        BadgeScale::Subject
    };
    Badge {
        label: label.to_owned(),
        long: label.to_owned(),
        scale,
    }
}

/// The badges of a synonym: its grammar mark first, then its labels.
/// Irregular verb forms (`{ran; run}`) are no badge, see [`irregular_forms`].
fn badges_of(synonym: &Synonym) -> Vec<Badge> {
    let grammar = synonym
        .grammar
        .iter()
        .filter(|code| !code.contains(';'))
        .map(|code| {
            let (label, long) = grammar_names(code).unwrap_or((code, code));
            Badge {
                label: label.to_owned(),
                long: long.to_owned(),
                scale: BadgeScale::Neutral,
            }
        });
    grammar
        .chain(synonym.labels.iter().map(|label| label_badge(label)))
        .collect()
}

/// The irregular forms of a verb as the file writes them, `{ran; run}`.
fn irregular_forms(synonym: &Synonym) -> Option<String> {
    synonym
        .grammar
        .iter()
        .find(|code| code.contains(';'))
        .map(|forms| format!("{{{forms}}}"))
}

// =========================================================
// What the query matched
// =========================================================

/// The folded query, and its second form when `ae`, `oe` or `ue` stand
/// for an umlaut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    direct: String,
    variant: Option<String>,
}

impl Query {
    /// `None` when the query has nothing to look up.
    pub fn new(typed: &str) -> Option<Self> {
        let folded = crate::input::fold::fold(typed)?;
        let variant = umlaut_variant(&folded.key);
        Some(Self {
            direct: folded.key,
            variant,
        })
    }

    fn key(&self, variant: bool) -> &str {
        match (variant, &self.variant) {
            (true, Some(variant)) => variant,
            _ => &self.direct,
        }
    }
}

/// Where `key` starts a word of `text`, as a byte range of `text`. A word
/// starts where no letter or digit comes before it. The fold drops the
/// leading `to`, `sich`, articles and placeholders, so the match is
/// searched in what the fold keeps and mapped back.
fn match_in(text: &str, key: &str) -> Option<Range<usize>> {
    let folded = fold_mapped(text)?;
    let at = folded
        .key
        .match_indices(key)
        .map(|(at, _)| at)
        .find(|&at| {
            folded.key[..at]
                .chars()
                .next_back()
                .is_none_or(|before| !before.is_alphanumeric())
        })?;
    Some(folded.source_range(at..at + key.len()))
}

// =========================================================
// A result row
// =========================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowText {
    pub title: String,
    /// The match in the title, as bytes of the title.
    pub title_match: Option<Range<usize>>,
    pub subtitle: String,
    /// The match in the subtitle, which only an alternative spelling has.
    pub subtitle_match: Option<Range<usize>>,
    pub badge: Option<Badge>,
    pub side: Side,
}

/// The row for part `part` of `entry`, found on `side`.
pub fn row_text(entry: &Entry, part: usize, side: Side, variant: bool, query: &Query) -> RowText {
    let key = query.key(variant);
    let empty = Part::default();
    let matched_part = entry.parts(side).get(part).unwrap_or(&empty);

    let mut title = String::new();
    let mut title_match = None;
    let mut matched_synonym = None;
    for (index, synonym) in matched_part.synonyms.iter().enumerate() {
        if index > 0 {
            title.push_str("; ");
        }
        let start = title.len();
        title.push_str(&synonym.shown);
        if title_match.is_none()
            && let Some(range) = match_in(&synonym.shown, key)
        {
            title_match = Some(start + range.start..start + range.end);
            matched_synonym = Some(index);
        }
    }

    // A hit on an alternative spelling has no match in the title. The
    // spelling shows under the translation as "also: ...".
    let mut subtitle = shown_text(entry.parts(side.other()).get(part).unwrap_or(&empty));
    let mut subtitle_match = None;
    if title_match.is_none() {
        for (index, synonym) in matched_part.synonyms.iter().enumerate() {
            let Some((spelling, range)) = synonym
                .alternatives
                .iter()
                .find_map(|spelling| match_in(spelling, key).map(|range| (spelling, range)))
            else {
                continue;
            };
            let also = format!(" · also: {spelling}");
            let start = subtitle.len() + " · also: ".len();
            subtitle.push_str(&also);
            subtitle_match = Some(start + range.start..start + range.end);
            matched_synonym = Some(index);
            break;
        }
    }

    // The grammar of a word is marked on both sides of the file, and the
    // English side has none for a verb's irregular forms, so a hit on
    // either side shows the badge of whichever side has one.
    let index = matched_synonym.unwrap_or(0);
    let badge = [
        matched_part,
        entry.parts(side.other()).get(part).unwrap_or(&empty),
    ]
    .iter()
    .find_map(|part| {
        part.synonyms
            .get(index)
            .and_then(|synonym| badges_of(synonym).into_iter().next())
    });
    RowText {
        title,
        title_match,
        subtitle,
        subtitle_match,
        badge,
        side,
    }
}

// =========================================================
// What the actions copy
// =========================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyTexts {
    /// The first synonym of the other side, without markup and with its
    /// `to`. An entry whose sides are the same word copies that word.
    pub translation: String,
    /// The part as shown on both sides: "German = English".
    pub pair: String,
}

pub fn copy_texts(entry: &Entry, part: usize, side: Side) -> CopyTexts {
    let empty = Part::default();
    let other = entry.parts(side.other()).get(part).unwrap_or(&empty);
    let german = entry.parts(Side::German).get(part).unwrap_or(&empty);
    let english = entry.parts(Side::English).get(part).unwrap_or(&empty);
    CopyTexts {
        translation: other
            .synonyms
            .first()
            .map(|synonym| synonym.plain.clone())
            .unwrap_or_default(),
        pair: format!("{} = {}", shown_text(german), shown_text(english)),
    }
}

// =========================================================
// The detail of an entry
// =========================================================

/// One pair of a form, a phrase or an example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairText {
    pub german: String,
    pub english: String,
    /// The hit was this pair.
    pub matched: bool,
}

/// The most pairs a detail shows.
pub const MAX_PAIRS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailText {
    /// The headword on the side that matched.
    pub headword: String,
    /// The headword on the other side.
    pub translation: String,
    pub badges: Vec<Badge>,
    /// The comments of the headword, such as "(Software)".
    pub comments: Vec<String>,
    pub irregular: Option<String>,
    pub forms: Vec<PairText>,
    pub phrases: Vec<PairText>,
    pub examples: Vec<PairText>,
    /// How many pairs the detail leaves out past [`MAX_PAIRS`].
    pub more: usize,
}

/// How a part after the headword is told. Forms come first in the file:
/// inflections of one word on each side. The rest are phrases, and a part
/// that ends in a sentence mark is an example.
fn is_form(german: &Part, english: &Part) -> bool {
    let short = |part: &Part| {
        part.synonyms.len() == 1
            && part.synonyms[0].plain.split_whitespace().count() <= 3
            && !part.synonyms[0].plain.ends_with(['.', '!', '?'])
    };
    short(german) && short(english)
}

pub fn detail_text(entry: &Entry, matched_part: usize, side: Side) -> DetailText {
    let empty = Part::default();
    let head = |side: Side| entry.parts(side).first().unwrap_or(&empty);
    let (matched_head, other_head) = (head(side), head(side.other()));

    let mut badges = Vec::new();
    for synonym in matched_head
        .synonyms
        .first()
        .into_iter()
        .chain(other_head.synonyms.first())
    {
        for badge in badges_of(synonym) {
            if !badges.contains(&badge) {
                badges.push(badge);
            }
        }
    }
    let mut comments: Vec<String> = Vec::new();
    for synonym in matched_head.synonyms.iter().chain(&other_head.synonyms) {
        for comment in &synonym.comments {
            if !comments.contains(comment) {
                comments.push(comment.clone());
            }
        }
    }
    let irregular = [matched_head, other_head]
        .iter()
        .filter_map(|part| part.synonyms.first())
        .find_map(irregular_forms);

    let mut forms = Vec::new();
    let mut phrases = Vec::new();
    let mut examples = Vec::new();
    let mut in_forms = true;
    let mut shown = 0;
    let mut more = 0;
    for index in 1..entry.parsed.german.len() {
        let (german, english) = (&entry.parsed.german[index], &entry.parsed.english[index]);
        let pair = PairText {
            german: shown_text(german),
            english: shown_text(english),
            matched: index == matched_part,
        };
        if pair.german.is_empty() && pair.english.is_empty() {
            continue;
        }
        if shown >= MAX_PAIRS && !pair.matched {
            more += 1;
            continue;
        }
        shown += 1;
        let sentence = |part: &Part| {
            part.synonyms
                .first()
                .is_some_and(|synonym| synonym.plain.ends_with(['.', '!', '?']))
        };
        if sentence(german) || sentence(english) {
            in_forms = false;
            examples.push(pair);
        } else if in_forms && is_form(german, english) {
            forms.push(pair);
        } else {
            in_forms = false;
            phrases.push(pair);
        }
    }

    DetailText {
        headword: plain_text(matched_head),
        translation: plain_text(other_head),
        badges,
        comments,
        irregular,
        forms,
        phrases,
        examples,
        more,
    }
}

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
