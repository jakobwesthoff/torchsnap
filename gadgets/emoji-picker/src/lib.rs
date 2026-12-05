// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Emoji Picker Gadget (WASM)
//
// Activated by the ":" prefix. Searches emoji by shortcode
// and keyword with two-pass nucleo matching: shortcode hits
// rank above label/tag hits for the same query. Copies the
// selected emoji character to the system clipboard via the
// `clipboard::write-text` host import.
//
// Data is a copy of the `emojibase-data` npm package in
// `src/emojibase/` (its README names the version), embedded at
// compile time via `include_str!`. Shortcodes are merged from
// both the GitHub and emojibase preset files for broader
// coverage.
//
// Frecency integration: the host records every selection
// automatically before dispatching `execute()` and applies
// score bonuses to `search()` results after they return —
// neither requires guest action. The guest only calls
// `frecency::top-items` directly to drive the empty-query
// browse mode, surfacing the user's most-used emoji when
// they open the picker with just ":".
// =========================================================

use std::collections::HashMap;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::limits::LIST_ITEMS;
use torchsnap_gadget_sdk::prelude::*;

/// The parsed catalogue the picker searches. It is parsed again at every
/// start: the host releases the component when the gadget is switched
/// off, so nothing carries over to keep.
struct EmojiPickerPlugin {
    entries: Vec<EmojiData>,
}

define_gadget!(EmojiPickerPlugin);

// =========================================================
// Tunables
// =========================================================

/// Upper bound on entries returned for an empty query (just
/// ":" typed). The host lists at most `LIST_ITEMS` rows of one
/// answer and cuts the rest, so the browse view sends no more.
const EMPTY_QUERY_LIMIT: usize = LIST_ITEMS;

/// Minimum frecency history before the empty-query grid
/// prefers the frecency ordering over the default emojibase
/// browse order. Below this threshold the frecency list
/// feels awkwardly sparse, so we fall back to the browse
/// order instead.
const FRECENCY_MIN_ITEMS: usize = 2;

/// Score bonus added to shortcode-match hits so they rank
/// above keyword-only hits for the same query.
const SHORTCODE_SCORE_BONUS: u32 = 100;

// =========================================================
// Embedded data
//
// Three JSON files of emojibase, baked into the binary.
// =========================================================

const EMOJI_DATA: &str = include_str!("emojibase/data.json");
const SHORTCODES_GITHUB: &str = include_str!("emojibase/shortcodes/github.json");
const SHORTCODES_EMOJIBASE: &str = include_str!("emojibase/shortcodes/emojibase.json");

// =========================================================
// Emojibase JSON shapes
//
// Only the fields we actually consume are listed — serde
// silently drops `skins`, `version`, `hexcode`, `text`,
// `type`, `subgroup`, etc. Keeping the struct minimal means
// an emojibase-data upgrade that adds new fields won't
// break the build.
// =========================================================

#[derive(Deserialize)]
struct EmojibaseEntry {
    emoji: String,
    label: String,
    #[serde(default)]
    tags: Vec<String>,
    group: Option<u32>,
    order: Option<u32>,
}

/// The shortcode files map hexcode → shortcode, but a single
/// emoji can carry multiple shortcodes (e.g. both `grinning`
/// and `grinning_face`). The untagged enum accepts both the
/// scalar and array shapes the JSON uses.
#[derive(Deserialize)]
#[serde(untagged)]
enum ShortcodeValue {
    Single(String),
    Multiple(Vec<String>),
}

impl ShortcodeValue {
    fn into_vec(self) -> Vec<String> {
        match self {
            ShortcodeValue::Single(s) => vec![s],
            ShortcodeValue::Multiple(v) => v,
        }
    }
}

// =========================================================
// Processed catalogue row
//
// What the picker queries against at search time, parsed once
// when the gadget starts.
// =========================================================

struct EmojiData {
    emoji: String,
    label: String,
    /// Shortcodes (without surrounding colons) merged from
    /// the GitHub and emojibase preset files. GitHub entries
    /// come first — their shortcodes are more recognisable
    /// to most users, so we prefer them as the display title.
    shortcodes: Vec<String>,
    tags: Vec<String>,
    group: Option<u32>,
    order: Option<u32>,
}

// =========================================================
// Parse + sort emojibase data
// =========================================================

fn parse_emoji_data() -> Vec<EmojiData> {
    let raw_entries: Vec<EmojibaseEntry> =
        serde_json::from_str(EMOJI_DATA).expect("parse embedded emoji data");

    // Shortcode files are keyed by hexcode (e.g. "1F680", "00A9").
    let github: HashMap<String, ShortcodeValue> =
        serde_json::from_str(SHORTCODES_GITHUB).expect("parse embedded GitHub shortcodes");
    let emojibase: HashMap<String, ShortcodeValue> =
        serde_json::from_str(SHORTCODES_EMOJIBASE).expect("parse embedded emojibase shortcodes");

    // Merge: GitHub first, then emojibase entries that aren't
    // already present for this hexcode. The resulting
    // ordering matters — `shortcodes.first()` becomes the
    // display title.
    let mut shortcode_map: HashMap<String, Vec<String>> = HashMap::new();
    for (hexcode, value) in github {
        shortcode_map
            .entry(hexcode)
            .or_default()
            .extend(value.into_vec());
    }
    for (hexcode, value) in emojibase {
        let existing = shortcode_map.entry(hexcode).or_default();
        for sc in value.into_vec() {
            if !existing.contains(&sc) {
                existing.push(sc);
            }
        }
    }

    let mut data: Vec<EmojiData> = raw_entries
        .into_iter()
        .map(|entry| {
            // Shortcode files spell each codepoint with at least
            // four hex digits (`00A9-FE0F`). Emojibase shortcode
            // files use the variation-selector-stripped form for
            // many entries, so we check both the full hexcode and
            // the stripped version before giving up.
            let hexcode = entry
                .emoji
                .chars()
                .map(|c| format!("{:04X}", c as u32))
                .collect::<Vec<_>>()
                .join("-");
            let hexcode_stripped = hexcode.replace("-FE0F", "");

            let shortcodes = shortcode_map
                .remove(&hexcode)
                .or_else(|| shortcode_map.remove(&hexcode_stripped))
                .unwrap_or_default();

            EmojiData {
                emoji: entry.emoji,
                label: entry.label,
                shortcodes,
                tags: entry.tags,
                group: entry.group,
                order: entry.order,
            }
        })
        .collect();

    // Sort by (group, order) so the browse view opens on
    // smileys. Entries without a group (regional indicator
    // letters, skin-tone modifiers, …) sort last — they
    // rarely make sense as a "here are the emoji" view.
    data.sort_by_key(|e| match (e.group, e.order) {
        (Some(g), Some(o)) => (0, g, o),
        _ => (1, 0, 0),
    });
    data
}

// =========================================================
// Char-offset → UTF-16-offset conversion
//
// nucleo's `pattern.indices()` returns positions into the
// `Utf32Str` representation — i.e. char indices. The WIT
// `scored-entry` record's `title-highlight-positions` and
// `subtitle-highlight-positions` fields must be UTF-16
// offsets, which is how the host reports them to the launcher. For
// ASCII shortcodes this is a pass-through; non-BMP chars
// in labels (rare but possible) expand to surrogate pairs
// (`len_utf16() == 2`).
// =========================================================

fn char_positions_to_utf16(s: &str, char_positions: &[u32]) -> Vec<u32> {
    // Precompute a cumulative offset table so a subsequent
    // sparse lookup is O(1) per position.
    let mut table: Vec<u32> = Vec::with_capacity(s.chars().count() + 1);
    let mut offset: u32 = 0;
    table.push(0);
    for c in s.chars() {
        offset += c.len_utf16() as u32;
        table.push(offset);
    }
    char_positions
        .iter()
        .map(|&p| table.get(p as usize).copied().unwrap_or(offset))
        .collect()
}

// =========================================================
// Empty query (just ":" typed)
//
// When the user has at least FRECENCY_MIN_ITEMS recorded
// selections, show those in frecency order. Otherwise fall
// back to the first EMPTY_QUERY_LIMIT entries of the
// emojibase browse order. Entries without
// shortcodes are filtered out — they have no displayable
// title.
//
// Scores are returned as 0: the host applies frecency
// bonuses on top of whatever the guest returns, so the
// final ordering naturally matches the frecency ranking
// without any double-counting on our side.
// =========================================================

fn empty_query_results(entries: &[EmojiData]) -> Vec<Scored<Command>> {
    if frecency::is_enabled() {
        let top = frecency::top_items(EMPTY_QUERY_LIMIT as u32);
        if top.len() >= FRECENCY_MIN_ITEMS {
            // Emoji character → catalogue row so we can look
            // up metadata for each recorded item_id.
            let by_emoji: HashMap<&str, &EmojiData> =
                entries.iter().map(|e| (e.emoji.as_str(), e)).collect();
            return top
                .iter()
                .filter_map(|item| {
                    let entry = by_emoji.get(item.item_id.as_str())?;
                    if entry.shortcodes.is_empty() {
                        return None;
                    }
                    Some(build_scored_entry(entry, 0, 0, &[], &[]))
                })
                .collect();
        }
    }

    entries
        .iter()
        .filter(|e| !e.shortcodes.is_empty())
        .take(EMPTY_QUERY_LIMIT)
        .map(|e| build_scored_entry(e, 0, 0, &[], &[]))
        .collect()
}

// =========================================================
// Two-pass nucleo scoring for non-empty queries
// =========================================================

/// Intermediate match state while we're still iterating
/// over pass 1 / pass 2 — converted into a scored row
/// once both passes have settled on a single hit per
/// entry.
struct EmojiMatch {
    score: u32,
    /// Char-indexed positions into the chosen shortcode
    /// (pass 1 hits) or empty (pass 2 hits).
    title_positions: Vec<u32>,
    /// Char-indexed positions into the label (pass 2 hits)
    /// or empty (pass 1 hits).
    subtitle_positions: Vec<u32>,
    /// Which shortcode was used for the match — pass 1
    /// picks the best-scoring one, pass 2 defaults to 0 so
    /// the default display title (first shortcode) is used.
    shortcode_idx: usize,
}

/// Every entry `query` matches, by catalogue index, unranked.
fn match_entries(query: &str, entries: &[EmojiData]) -> HashMap<usize, EmojiMatch> {
    // `prefer_prefix` gives shortcodes that start with the
    // query (`hug` → `hugs`) a distance-weighted bonus,
    // keeping prefix hits above mid-word matches like
    // `shrug`.
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut char_buf = Vec::new();
    let mut indices_buf = Vec::new();

    // Track which entries matched in pass 1 so pass 2 can
    // skip them. Using `HashMap` keyed by entry index keeps
    // us from paying for duplicate pass-2 matches.
    let mut matched: HashMap<usize, EmojiMatch> = HashMap::new();

    // ---------------------------------------------------------
    // Pass 1: match against each entry's shortcodes. A single
    // entry can carry several shortcodes (e.g. both `grinning`
    // and `grinning_face`); we pick the one with the highest
    // boosted score as the display title.
    // ---------------------------------------------------------
    for (idx, entry) in entries.iter().enumerate() {
        let mut best_score: Option<u32> = None;
        let mut best_positions: Vec<u32> = Vec::new();
        let mut best_shortcode_idx = 0;

        for (sc_idx, shortcode) in entry.shortcodes.iter().enumerate() {
            indices_buf.clear();
            let haystack = Utf32Str::new(shortcode, &mut char_buf);
            if let Some(score) = pattern.indices(haystack, &mut matcher, &mut indices_buf) {
                let boosted = score + SHORTCODE_SCORE_BONUS;
                if best_score.is_none_or(|s| boosted > s) {
                    best_score = Some(boosted);
                    best_positions = indices_buf.clone();
                    best_shortcode_idx = sc_idx;
                }
            }
        }

        if let Some(score) = best_score {
            matched.insert(
                idx,
                EmojiMatch {
                    score,
                    title_positions: best_positions,
                    subtitle_positions: Vec::new(),
                    shortcode_idx: best_shortcode_idx,
                },
            );
        }
    }

    // ---------------------------------------------------------
    // Pass 2: match against `label + " " + tags` for entries
    // not already matched. Positions that land in the tag
    // region are discarded — the launcher only renders the
    // label, so highlighting those would point into
    // whitespace the user never sees.
    // ---------------------------------------------------------
    for (idx, entry) in entries.iter().enumerate() {
        if matched.contains_key(&idx) {
            continue;
        }

        let combined = if entry.tags.is_empty() {
            entry.label.clone()
        } else {
            format!("{} {}", entry.label, entry.tags.join(" "))
        };

        indices_buf.clear();
        let haystack = Utf32Str::new(&combined, &mut char_buf);
        if let Some(score) = pattern.indices(haystack, &mut matcher, &mut indices_buf) {
            let label_char_len = entry.label.chars().count() as u32;
            let subtitle_positions: Vec<u32> = indices_buf
                .iter()
                .copied()
                .filter(|&p| p < label_char_len)
                .collect();

            matched.insert(
                idx,
                EmojiMatch {
                    score,
                    title_positions: Vec::new(),
                    subtitle_positions,
                    shortcode_idx: 0,
                },
            );
        }
    }
    matched
}

fn search_entries(query: &str, entries: &[EmojiData]) -> Vec<Scored<Command>> {
    let matched = match_entries(query, entries);

    // The host keeps the first `LIST_ITEMS` rows of an answer in
    // the gadget's order and sorts only what it kept, so the best
    // matches go first and the rest stay here. The catalogue index
    // breaks ties, which keeps the order the same on every search
    // (`matched` is a `HashMap`).
    let mut ranked: Vec<(usize, EmojiMatch)> = matched.into_iter().collect();
    ranked.sort_by(|(a_idx, a), (b_idx, b)| b.score.cmp(&a.score).then(a_idx.cmp(b_idx)));

    // Build the outgoing rows. Entries without a shortcode can't
    // render a meaningful title, so they're dropped before the
    // limit counts them.
    ranked
        .into_iter()
        .filter_map(|(idx, m)| {
            let entry = &entries[idx];
            if entry.shortcodes.is_empty() {
                return None;
            }

            // Adjust pass-1 title positions by +1 to account
            // for the leading ":" we prepend to the displayed
            // shortcode. Pass-2 matches don't produce title
            // positions, so this is a no-op for them.
            let adjusted_title: Vec<u32> = m.title_positions.iter().map(|p| p + 1).collect();

            Some(build_scored_entry(
                entry,
                m.shortcode_idx,
                m.score,
                &adjusted_title,
                &m.subtitle_positions,
            ))
        })
        .take(LIST_ITEMS)
        .collect()
}

// =========================================================
// Render one emoji as a scored row
//
// `shortcode_idx` picks which shortcode becomes the display
// title — pass-1 matches pass the matching index, everything
// else (pass-2, empty-query, fallback) passes 0. Position
// slices are char-indexed into the pre-format title and
// subtitle strings; this function handles the UTF-16
// conversion right before packing the record.
// =========================================================

fn build_scored_entry(
    entry: &EmojiData,
    shortcode_idx: usize,
    score: u32,
    title_char_positions: &[u32],
    subtitle_char_positions: &[u32],
) -> Scored<Command> {
    let display_shortcode = entry
        .shortcodes
        .get(shortcode_idx)
        .or_else(|| entry.shortcodes.first())
        .map(String::as_str)
        .unwrap_or("");
    let title = format!(":{display_shortcode}:");
    let subtitle = entry.label.clone();

    let title_highlights = char_positions_to_utf16(&title, title_char_positions);
    let subtitle_highlights = char_positions_to_utf16(&subtitle, subtitle_char_positions);

    // Copying is what a user picks an emoji for, so Enter copies it;
    // the copy key does the same.
    ui::item(entry.emoji.as_str(), title)
        .subtitle(subtitle)
        .icon(Icon::Emoji(entry.emoji.clone()))
        .title_highlights(title_highlights)
        .subtitle_highlights(subtitle_highlights)
        .primary("Copy to Clipboard", Command::Copy(entry.emoji.clone()))
        .copy(Action::new(Command::Copy(entry.emoji.clone())))
        .scored(score)
}

/// What an emoji's action does: copy the emoji itself.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    Copy(String),
}

// =========================================================
// The gadget
//
// Prefix-only: it contributes no catalog entries, so typing a
// plain word like "grinning" won't surface emoji in the
// always-on catalog.
// =========================================================

impl Gadget for EmojiPickerPlugin {
    type Msg = Command;
    const PREFIXES: &'static [&'static str] = &[":"];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let entries = parse_emoji_data();
        info!("Emoji picker enabled");
        Ok((EmojiPickerPlugin { entries }, Cmd::none()))
    }

    fn stop(self) {
        info!("Emoji picker disabled");
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        // The host has already recorded the frecency selection
        // by the time this runs.
        let GadgetEvent::Msg(Command::Copy(emoji)) = event else {
            return Cmd::none();
        };
        match clipboard::write_text(&emoji) {
            Ok(()) => Cmd::dismiss(),
            Err(error) => Cmd::show_message(format!("write emoji to clipboard: {error}")),
        }
    }

    fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
    ) -> (SearchResponse<Command>, Cmd<Command>) {
        // Outside prefix mode we have nothing to contribute;
        // returning `nothing()` lets the host route the query
        // to other always-on gadgets.
        if matched_prefix.is_none() {
            return (SearchResponse::nothing(), Cmd::none());
        }

        let results = if query.is_empty() {
            empty_query_results(&self.entries)
        } else {
            search_entries(query, &self.entries)
        };
        (SearchResponse::results(results), Cmd::none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ----- the gadget against the fakes ----------------------

    use torchsnap_gadget_sdk::testing::{self, Fakes};
    use torchsnap_gadget_sdk::torchsnap::host::frecency::FrecencyItem;

    fn started() -> testing::TestGadget<EmojiPickerPlugin> {
        testing::start::<EmojiPickerPlugin>().expect("the emoji picker starts")
    }

    fn keys(response: &SearchResponse<Command>) -> Vec<String> {
        response
            .rows()
            .iter()
            .map(|row| row.item.key().to_owned())
            .collect()
    }

    fn used(emoji: &str, score: u32) -> FrecencyItem {
        FrecencyItem {
            item_id: emoji.to_owned(),
            score,
        }
    }

    #[test]
    fn start_parses_the_embedded_catalogue() {
        let mut gadget = started();
        let count = testing::with_gadget(&mut gadget, |picker| picker.entries.len());
        assert!(count > 1_000, "{count} entries");
    }

    #[test]
    fn a_shortcode_behind_the_prefix_finds_its_emoji() {
        let gadget = started();
        let (response, _) = testing::search_with_prefix(&gadget, ":", "crab");
        assert!(keys(&response).contains(&"🦀".to_owned()));
    }

    #[test]
    fn a_query_without_the_prefix_takes_no_part() {
        let gadget = started();
        assert!(testing::search(&gadget, "crab").0.is_nothing());
    }

    #[test]
    fn the_empty_query_lists_the_recent_emoji_in_frecency_order() {
        let gadget = started();
        Fakes::current().set_frecency(true, vec![used("🚀", 9), used("🦀", 5)]);
        let (response, _) = testing::search_with_prefix(&gadget, ":", "");
        assert_eq!(keys(&response), ["🚀", "🦀"]);
    }

    #[test]
    fn too_little_frecency_history_falls_back_to_the_browse_order() {
        let gadget = started();
        Fakes::current().set_frecency(true, vec![used("🚀", 9)]);
        let (response, _) = testing::search_with_prefix(&gadget, ":", "");
        assert_eq!(response.rows().len(), LIST_ITEMS);
        assert_ne!(keys(&response), ["🚀"]);
    }

    #[test]
    fn a_host_without_frecency_gets_the_browse_order() {
        let gadget = started();
        Fakes::current().set_frecency(false, vec![used("🚀", 9), used("🦀", 5)]);
        let (response, _) = testing::search_with_prefix(&gadget, ":", "");
        assert_eq!(response.rows().len(), LIST_ITEMS);
    }

    #[test]
    fn a_one_letter_query_keeps_its_best_matches_within_the_list_limit() {
        let mut gadget = started();
        // A one-character pattern matches every shortcode that holds the
        // character, so this counts the matches without the scorer.
        let holding_a = testing::with_gadget(&mut gadget, |picker| {
            picker
                .entries
                .iter()
                .filter(|entry| entry.shortcodes.iter().any(|code| code.contains('a')))
                .count()
        });
        assert!(holding_a > LIST_ITEMS, "{holding_a} entries hold an `a`");

        let (response, _) = testing::search_with_prefix(&gadget, ":", "a");

        assert_eq!(
            response.rows().len(),
            LIST_ITEMS,
            "the host lists no more rows of one answer"
        );
        let scores: Vec<u32> = response.rows().iter().map(|row| row.score).collect();
        assert!(
            scores.windows(2).all(|pair| pair[0] >= pair[1]),
            "the rows come best first"
        );
        assert!(
            keys(&response).contains(&"\u{1F170}\u{FE0F}".to_owned()),
            "the exact shortcode `a` is among the best"
        );
    }

    #[test]
    fn a_one_letter_query_sends_the_best_scoring_matches() {
        let mut gadget = started();
        // Every score the query earns, best first, of the entries a row
        // can show (an entry needs a shortcode for its title).
        let mut every_score = testing::with_gadget(&mut gadget, |picker| {
            match_entries("a", &picker.entries)
                .into_iter()
                .filter(|(idx, _)| !picker.entries[*idx].shortcodes.is_empty())
                .map(|(_, found)| found.score)
                .collect::<Vec<u32>>()
        });
        every_score.sort_unstable_by(|a, b| b.cmp(a));
        assert!(
            every_score.len() > LIST_ITEMS,
            "{} matches",
            every_score.len()
        );

        let (response, _) = testing::search_with_prefix(&gadget, ":", "a");

        let mut sent: Vec<u32> = response.rows().iter().map(|row| row.score).collect();
        sent.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(
            sent,
            every_score[..LIST_ITEMS],
            "the rows sent are the best-scoring matches"
        );
    }

    #[test]
    fn copying_an_emoji_writes_the_clipboard_and_dismisses() {
        let mut gadget = started();
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Copy("🦀".into())));
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("🦀"));
    }

    #[test]
    fn a_failing_clipboard_shows_the_error_and_writes_no_record_of_its_own() {
        let mut gadget = started();
        Fakes::current().fail_clipboard(true);
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Copy("🦀".into())));
        match cmd.effects() {
            [Effect::ShowMessage(text)] => {
                assert!(text.starts_with("write emoji to clipboard: "), "{text}")
            }
            other => panic!("expected the failure message, got {other:?}"),
        }
        let errors = Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error))
            .count();
        assert_eq!(errors, 0);
    }

    #[test]
    fn emoji_rows_copy_the_emoji_on_enter_and_on_the_copy_key() {
        let data = parse_emoji_data();
        let crab = data
            .iter()
            .find(|e| e.emoji == "🦀")
            .expect("embedded data has the crab");
        let scored = build_scored_entry(crab, 0, 7, &[], &[]);
        assert_eq!(scored.score, 7);
        assert_eq!(scored.item.key(), "🦀");
        assert_eq!(scored.item.icon_ref(), Some(&Icon::Emoji("🦀".into())));
        assert_eq!(scored.item.subtitle_text(), Some(crab.label.as_str()));
        let actions = scored.item.actions();
        assert_eq!(
            actions.primary,
            Some(Action::labeled(
                "Copy to Clipboard",
                Command::Copy("🦀".into())
            ))
        );
        assert_eq!(actions.copy, Some(Action::new(Command::Copy("🦀".into()))));
        assert_eq!(actions.iter().count(), 2);
    }

    fn shortcodes_for(data: &[EmojiData], label: &str) -> Vec<String> {
        data.iter()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("embedded data has an emoji labelled {label:?}"))
            .shortcodes
            .clone()
    }

    // Shortcode files key codepoints below U+1000 with leading
    // zeros (`00A9-FE0F`), so these are the emoji a hexcode
    // without padding cannot find.
    #[test]
    fn emoji_with_low_codepoints_get_their_shortcodes() {
        let data = parse_emoji_data();
        for label in [
            "copyright",
            "registered",
            "keycap: #",
            "keycap: *",
            "keycap: 0",
        ] {
            assert!(
                !shortcodes_for(&data, label).is_empty(),
                "{label} should have shortcodes"
            );
        }
    }

    // Entries without shortcodes are dropped from every result
    // list, so a grouped emoji without them is unreachable.
    #[test]
    fn every_grouped_emoji_has_shortcodes() {
        let data = parse_emoji_data();
        let unreachable: Vec<&str> = data
            .iter()
            .filter(|e| e.group.is_some() && e.shortcodes.is_empty())
            .map(|e| e.label.as_str())
            .collect();
        assert!(unreachable.is_empty(), "no shortcodes for {unreachable:?}");
    }
}
