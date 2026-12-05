// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Emoji Picker Gadget (WASM)
//
// Typing ":" opens the picker view: a grid of emoji the user
// moves through with all four arrows, and under it a caption
// line with the selected emoji's shortcode and name, the
// query's matches marked. What is typed after ":"
// filters the grid by shortcode, name and keyword, with two
// passes: shortcode hits rank above name and keyword hits.
// Enter copies the emoji to the clipboard through the
// `clipboard::write-text` host import.
//
// Data is a copy of the `emojibase-data` npm package in
// `src/emojibase/` (its README names the version), embedded at
// compile time via `include_str!`. Shortcodes are merged from
// both the GitHub and emojibase preset files for broader
// coverage.
//
// Frecency: the view sets `RECORD_FRECENCY`, so the host
// records each copied emoji. The picker reads the records
// back through `frecency::top-items`: the empty query shows
// the most used emoji first, and a typed query lifts a used
// emoji by its frecency score.
// =========================================================

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{
    ActionableProps, DivProps, IconProps, Layout, Sizing, TextProps,
};
use torchsnap_gadget_sdk::ui::tokens::{
    Align, Axis, Color, IconSize, Justify, Look, Radius, Step, Style, TextSize,
};

/// The gadget holds the parsed catalogue, which every session of the
/// picker shares. It is parsed again at every start: the host releases
/// the component when the gadget is switched off, so nothing carries over
/// to keep.
struct EmojiPickerPlugin {
    catalogue: Arc<Catalogue>,
}

define_gadget!(EmojiPickerPlugin, views: [PickerView]);

// =========================================================
// Tunables
// =========================================================

/// Minimum frecency history before the empty-query grid
/// prefers the frecency ordering over the default emojibase
/// browse order. Below this threshold the frecency list
/// feels awkwardly sparse, so we fall back to the browse
/// order instead.
const MIN_FRECENCY_ITEMS: usize = 2;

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
// Two-pass matching for a typed query
//
// Both passes run `ui::rank`, the matcher and configuration of
// the host's catalog: shortcodes first, then name and keywords
// of the entries no shortcode matched. `prefer_prefix` in that
// configuration keeps shortcodes that start with the query
// (`hug` finds `hugs`) above mid-word matches like `shrug`.
// =========================================================

/// One entry's match, before the frecency bonus.
struct EmojiMatch {
    score: u32,
    /// The shortcode that matched best, which becomes the title; the
    /// first one for a name or keyword match.
    shortcode_idx: usize,
    /// UTF-16 offsets into the title `:<shortcode>:`, for a shortcode
    /// match.
    title_highlights: Vec<u32>,
    /// UTF-16 offsets into the name, for a name match.
    subtitle_highlights: Vec<u32>,
}

/// Every entry with a shortcode that `query` matches, by entry index,
/// unranked. `None` when the query filters and ranks nothing, as one of
/// only whitespace or matcher syntax (`^`, `!`) does: the matcher then
/// keeps every shortcode at score 0.
fn match_entries(query: &str, entries: &[EmojiData]) -> Option<HashMap<usize, EmojiMatch>> {
    // ---------------------------------------------------------
    // Pass 1: each shortcode on its own, keyed by its place in
    // `codes`. An entry can carry several (`grinning` and
    // `grinning_face`); the best one becomes the title.
    // ---------------------------------------------------------
    let codes: Vec<(usize, usize)> = entries
        .iter()
        .enumerate()
        .flat_map(|(index, entry)| (0..entry.shortcodes.len()).map(move |code| (index, code)))
        .collect();
    let rows = codes.iter().enumerate().map(|(key, &(index, code))| {
        ui::item::<Never>(key.to_string(), entries[index].shortcodes[code].as_str())
    });
    let ranked = ui::rank(query, rows);
    // A match scores above 0, so every shortcode kept at 0 means the
    // query asked for nothing.
    if ranked.len() == codes.len() && ranked.first().is_none_or(|row| row.score == 0) {
        return None;
    }

    let mut matched: HashMap<usize, EmojiMatch> = HashMap::new();
    for row in ranked {
        let (index, code) = codes[row_index(&row.item)];
        // `rank` puts the best first and keeps the given order on equal
        // scores, so an entry's first row is its best shortcode, the
        // earlier one on a tie.
        matched.entry(index).or_insert_with(|| EmojiMatch {
            score: row.score + SHORTCODE_SCORE_BONUS,
            shortcode_idx: code,
            // The title puts a ":", one UTF-16 unit, before the shortcode.
            title_highlights: row
                .item
                .title_highlight_offsets()
                .iter()
                .map(|offset| offset + 1)
                .collect(),
            subtitle_highlights: Vec::new(),
        });
    }

    // ---------------------------------------------------------
    // Pass 2: name and keywords of the entries no shortcode
    // matched. `rank` matches the name alone first and lights it.
    // A query whose words spread over name and keywords matches
    // their joined text and lights nothing, as only the name
    // shows.
    // ---------------------------------------------------------
    let rest: Vec<ui::Item<Never>> = entries
        .iter()
        .enumerate()
        .filter(|(index, entry)| !entry.shortcodes.is_empty() && !matched.contains_key(index))
        .map(|(index, entry)| {
            ui::item(index.to_string(), entry.label.as_str())
                .keywords(entry.tags.iter().map(String::as_str))
        })
        .collect();
    for row in ui::rank(query, rest) {
        matched.insert(
            row_index(&row.item),
            EmojiMatch {
                score: row.score,
                shortcode_idx: 0,
                title_highlights: Vec::new(),
                subtitle_highlights: row.item.title_highlight_offsets().to_vec(),
            },
        );
    }
    Some(matched)
}

/// The index a pass gave a row as its key.
fn row_index(row: &ui::Item<Never>) -> usize {
    row.key()
        .parse()
        .expect("each pass keys its rows by an index")
}

/// What a picker session searches: the parsed entries and, for the emoji
/// a row can show, the entry each one is.
struct Catalogue {
    entries: Vec<EmojiData>,
    /// Emoji character to entry index. Only entries with a shortcode are
    /// in it: an entry without one has no title to show.
    by_emoji: HashMap<String, usize>,
}

impl Catalogue {
    fn new(entries: Vec<EmojiData>) -> Self {
        let by_emoji = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !entry.shortcodes.is_empty())
            .map(|(index, entry)| (entry.emoji.clone(), index))
            .collect();
        Catalogue { entries, by_emoji }
    }
}

impl EmojiData {
    /// The shortcode at `shortcode` between colons, the first one when
    /// there is no such shortcode.
    fn title(&self, shortcode: usize) -> String {
        let code = self
            .shortcodes
            .get(shortcode)
            .or_else(|| self.shortcodes.first())
            .map(String::as_str)
            .unwrap_or("");
        format!(":{code}:")
    }
}

// =========================================================
// Frecency
//
// The host keeps a copy from the grid under the cell's key for
// the view `picker`. A copy from the search rows the picker
// answered before it had a view was kept for the result list.
// Both count for the emoji, so the picker reads both groups.
// =========================================================

/// The used emoji by entry index with the sum of their frecency scores,
/// the most used first. Empty when the host keeps no frecency.
fn used_emoji(catalogue: &Catalogue) -> Vec<(usize, u32)> {
    if !frecency::is_enabled() {
        return Vec::new();
    }
    // Every emoji may stand in both groups.
    let limit = u32::try_from(catalogue.entries.len()).unwrap_or(u32::MAX);

    let mut used: Vec<(usize, u32)> = Vec::new();
    let mut position: HashMap<usize, usize> = HashMap::new();
    let from_view = frecency::top_items(Some(PickerView::NAME), limit);
    let from_search_rows = frecency::top_items(None, limit);
    for item in from_view.into_iter().chain(from_search_rows) {
        let Some(&index) = catalogue.by_emoji.get(item.key.as_str()) else {
            continue;
        };
        match position.get(&index) {
            Some(&at) => used[at].1 = used[at].1.saturating_add(item.score),
            None => {
                position.insert(index, used.len());
                used.push((index, item.score));
            }
        }
    }
    // A stable sort, so emoji of equal sums keep the host's order.
    used.sort_by_key(|&(_, score)| Reverse(score));
    used
}

// =========================================================
// What the grid shows
// =========================================================

/// One cell of the grid: the entry, which of its shortcodes is the title,
/// and the highlights as UTF-16 offsets into the title and the name.
struct Found {
    index: usize,
    shortcode: usize,
    title_highlights: Vec<u32>,
    subtitle_highlights: Vec<u32>,
}

impl Found {
    /// The entry under its first shortcode, nothing lit.
    fn plain(index: usize) -> Self {
        Found {
            index,
            shortcode: 0,
            title_highlights: Vec::new(),
            subtitle_highlights: Vec::new(),
        }
    }
}

/// The cells for `query`, in the order the grid shows them.
fn find(catalogue: &Catalogue, query: &str) -> Vec<Found> {
    let used = used_emoji(catalogue);
    // A blank query needs no row for every shortcode to tell.
    let matched = if query.trim().is_empty() {
        None
    } else {
        match_entries(query, &catalogue.entries)
    };
    let Some(matched) = matched else {
        return browse(catalogue, &used);
    };
    let bonus: HashMap<usize, u32> = used.into_iter().collect();
    rank_matches(matched, &bonus)
}

/// The empty query: the used emoji once there are enough of them, else
/// every emoji with a shortcode in the browse order.
fn browse(catalogue: &Catalogue, used: &[(usize, u32)]) -> Vec<Found> {
    if used.len() >= MIN_FRECENCY_ITEMS {
        return used.iter().map(|&(index, _)| Found::plain(index)).collect();
    }
    catalogue
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.shortcodes.is_empty())
        .map(|(index, _)| Found::plain(index))
        .collect()
}

/// The matches best first. An emoji's frecency score in `bonus` adds to
/// its match score, as the host adds it to search rows, so the emoji the
/// user picks rise. The entry index breaks ties, which keeps the order
/// the same on every search (`matched` is a `HashMap`).
fn rank_matches(matched: HashMap<usize, EmojiMatch>, bonus: &HashMap<usize, u32>) -> Vec<Found> {
    let mut ranked: Vec<(u32, Found)> = matched
        .into_iter()
        .map(|(index, found)| {
            let score = found
                .score
                .saturating_add(bonus.get(&index).copied().unwrap_or(0));
            let cell = Found {
                index,
                shortcode: found.shortcode_idx,
                title_highlights: found.title_highlights,
                subtitle_highlights: found.subtitle_highlights,
            };
            (score, cell)
        })
        .collect();
    ranked.sort_by(|(a_score, a), (b_score, b)| b_score.cmp(a_score).then(a.index.cmp(&b.index)));
    ranked.into_iter().map(|(_, cell)| cell).collect()
}

// =========================================================
// The picker view, behind ":"
// =========================================================

/// What a cell's action does: copy the emoji itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum PickerMsg {
    Copy(String),
}

/// One session of the picker: the cells for what is typed after ":" and
/// the cell the selection rests on, which the caption names. It filters
/// the catalogue itself; the host tells it where the selection rests.
struct PickerView {
    catalogue: Arc<Catalogue>,
    /// Shared with the grid's cell source, which builds the cells of the
    /// excerpt from it.
    matches: Arc<[Found]>,
    /// The emoji the host last said the selection rests on. `None` until
    /// it says, and again after a query, when the selection starts over
    /// on the first match.
    selected: Option<String>,
}

impl View for PickerView {
    const NAME: &'static str = "picker";
    const PREFIX: Option<&'static str> = Some(":");
    const RECORD_FRECENCY: bool = true;

    type Context = EmojiPickerPlugin;
    type Msg = PickerMsg;

    fn open(
        picker: &EmojiPickerPlugin,
        request: OpenRequest,
    ) -> Result<(Self, Cmd<PickerMsg>), String> {
        let catalogue = Arc::clone(&picker.catalogue);
        let matches = find(&catalogue, &request.query).into();
        let view = PickerView {
            catalogue,
            matches,
            selected: None,
        };
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &EmojiPickerPlugin, event: Event<PickerMsg>) -> Cmd<PickerMsg> {
        match event {
            Event::Query(query) => {
                self.matches = find(&self.catalogue, &query).into();
                self.selected = None;
                Cmd::none()
            }
            Event::Selected { key, .. } => {
                self.selected = key;
                Cmd::none()
            }
            Event::Msg(PickerMsg::Copy(emoji)) => match clipboard::write_text(&emoji) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("write emoji to clipboard: {error}")),
            },
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<PickerMsg> {
        let entries = &self.catalogue.entries;
        let Some(named) = self.captioned() else {
            return filling_column(vec![ui::empty_state(ui::EmptyState::new("No emoji match"))]);
        };
        // Every match goes in as a source; the SDK asks it for the cells of
        // the excerpt the host asks for. The grid is the view's only stop,
        // so it takes the search field's arrows, all four while it has more
        // than one column.
        let (catalogue, matches) = (Arc::clone(&self.catalogue), Arc::clone(&self.matches));
        let cells = ui::RowSource::new(matches.len(), move |range: Range<usize>| {
            matches[range]
                .iter()
                .map(|found| cell(&catalogue.entries, found))
                .collect()
        });
        let grid = ui::grid(ui::Grid::new("emoji", "Emoji", MIN_CELL_WIDTH, 1.0, cells));
        filling_column(vec![grid_pane(grid), caption(entries, named)])
    }

    /// The selection, which the caption names.
    fn subscriptions(&self) -> Sub<PickerMsg> {
        Sub::selection()
    }
}

/// The least width of a cell: ten square cells across the launcher.
const MIN_CELL_WIDTH: f32 = 64.0;

/// The caption's height: a line of `base` text, 20 points high, with 4
/// points above and below.
const CAPTION_HEIGHT: f32 = 28.0;

impl PickerView {
    /// The match the caption names: the one the selection rests on, else
    /// the first, where the selection starts. `None` without matches.
    fn captioned(&self) -> Option<&Found> {
        let entries = &self.catalogue.entries;
        self.selected
            .as_deref()
            .and_then(|key| {
                self.matches
                    .iter()
                    .find(|found| entries[found.index].emoji == key)
            })
            .or_else(|| self.matches.first())
    }
}

/// `parts` one above the other in a column as tall as the view. The
/// kit's `column` is only as tall as its content, and a grid takes its
/// height from its parent.
fn filling_column(parts: Vec<ui::Primitive<PickerMsg>>) -> ui::Primitive<PickerMsg> {
    let mut column = ui::column(ui::Column::new(parts));
    if let ui::Primitive::Div(div) = &mut column {
        div.sizing.grow = 1.0;
        div.sizing.min.height = ui::Size::Points(0.0);
    }
    column
}

/// The grid in the room the caption leaves: the pane grows into the
/// column's free height, and its least height of 0 lets it get shorter
/// than the grid's content, so the grid scrolls instead of pushing the
/// caption out.
fn grid_pane(grid: ui::Primitive<PickerMsg>) -> ui::Primitive<PickerMsg> {
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            ..Layout::default()
        },
        sizing: Sizing {
            grow: 1.0,
            min: ui::Dimensions {
                width: ui::Size::Auto,
                height: ui::Size::Points(0.0),
            },
            ..Sizing::default()
        },
        children: vec![grid],
        ..DivProps::default()
    })
}

/// The line under the grid that names the selected cell: its shortcode,
/// then its name muted, the query's matches marked in both. The grid has
/// no room for a name in its cells, and the line stays in sight however
/// far the grid scrolls.
fn caption(entries: &[EmojiData], found: &Found) -> ui::Primitive<PickerMsg> {
    let entry = &entries[found.index];
    let line = |text: &str, color: Color, highlights: &[u32]| {
        ui::Primitive::from(TextProps {
            text: ui::Block::sanitized(text),
            size: TextSize::Base,
            color,
            max_lines: Some(1),
            highlights: highlights.to_vec(),
            ..TextProps::default()
        })
    };
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: ui::Space::Points(8.0),
            padding: ui::Edges {
                left: ui::Space::Points(16.0),
                right: ui::Space::Points(16.0),
                ..ui::Edges::default()
            },
            ..Layout::default()
        },
        sizing: Sizing {
            size: ui::Dimensions {
                width: ui::Size::Auto,
                height: ui::Size::Points(CAPTION_HEIGHT),
            },
            shrink: 0.0,
            ..Sizing::default()
        },
        children: vec![
            line(
                &entry.title(found.shortcode),
                Color::Text,
                &found.title_highlights,
            ),
            line(&entry.label, Color::TextMuted, &found.subtitle_highlights),
        ],
        ..DivProps::default()
    })
}

/// A cell: the emoji in the middle of a frame whose edge turns to the
/// accent while the cell is selected. Its label, the shortcode, is what
/// a screen reader says. Enter (the primary slot), a click and Cmd+C (the
/// copy slot) copy the emoji.
fn cell(entries: &[EmojiData], found: &Found) -> ui::Primitive<PickerMsg> {
    let entry = &entries[found.index];
    let copy = PickerMsg::Copy(entry.emoji.clone());
    let emoji = ui::Primitive::from(IconProps {
        icon: Icon::Emoji(entry.emoji.clone()),
        size: IconSize::Xl,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let edge = |color| ui::Edges::all(Some(color));
    let frame = ui::Primitive::from(DivProps {
        layout: Layout {
            align: Align::Center,
            justify: Justify::Center,
            ..Layout::default()
        },
        sizing: Sizing {
            size: ui::Dimensions {
                width: ui::Size::Fraction(1.0),
                height: ui::Size::Fraction(1.0),
            },
            ..Sizing::default()
        },
        look: Look {
            base: Style {
                border: edge(Color::Clear),
                border_width: Some(2.0),
                radius: Some(Radius::Lg),
                ..Style::default()
            },
            selected: Some(Style {
                border: edge(Color::Accent(Step::of(9))),
                ..Style::default()
            }),
            ..Look::default()
        },
        children: vec![emoji],
        ..DivProps::default()
    });
    ui::Primitive::from(ActionableProps {
        key: entry.emoji.as_str().into(),
        label: entry.title(found.shortcode).into(),
        actions: Actions::new()
            .primary("Copy to Clipboard", copy.clone())
            .copy(copy),
        disabled: false,
        // The shortcode goes into the search field while the cell is
        // selected, so it can be kept or edited. An emoji without one has
        // nothing to show.
        query_preview: (!entry.shortcodes.is_empty()).then(|| entry.title(found.shortcode).into()),
        child: frame,
    })
}

// =========================================================
// The gadget
// =========================================================

impl Gadget for EmojiPickerPlugin {
    // Every action belongs to a cell of the view.
    type Msg = Never;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Never>), String> {
        let catalogue = Arc::new(Catalogue::new(parse_emoji_data()));
        info!("Emoji picker enabled");
        Ok((EmojiPickerPlugin { catalogue }, Cmd::none()))
    }

    fn stop(self) {
        info!("Emoji picker disabled");
    }

    // `query` keeps its default: ":" belongs to the view, and the picker
    // has no rows without it.
}

#[cfg(test)]
mod tests;
