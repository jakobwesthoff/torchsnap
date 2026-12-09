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
// filters the grid by shortcode, name and tag; shortcode hits
// rank above name and tag hits.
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
/// above name and tag hits for the same query.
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
    /// The name, then the emojibase tags: what a query finds an emoji by
    /// when none of its shortcodes matches.
    words: Vec<String>,
    group: Option<u32>,
    order: Option<u32>,
}

impl EmojiData {
    fn new(
        emoji: String,
        label: String,
        shortcodes: Vec<String>,
        tags: Vec<String>,
        group: Option<u32>,
        order: Option<u32>,
    ) -> Self {
        let mut words = Vec::with_capacity(1 + tags.len());
        words.push(label.clone());
        words.extend(tags);
        EmojiData {
            emoji,
            label,
            shortcodes,
            words,
            group,
            order,
        }
    }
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

            EmojiData::new(
                entry.emoji,
                entry.label,
                shortcodes,
                entry.tags,
                entry.group,
                entry.order,
            )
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
// Matching a typed query
//
// `ui::Matcher` runs the matcher and configuration of the
// host's catalog. `prefer_prefix` in that configuration keeps
// shortcodes that start with the query (`hug` finds `hugs`)
// above mid-word matches like `shrug`. A shortcode match ranks
// above a match on the name or a tag, as the shortcode is what
// the user types after ":".
// =========================================================

/// The score of `entry` for `matcher`'s query, before the frecency
/// bonus: its best shortcode with the shortcode bonus, else its words.
/// `None` when nothing matches, and for an entry without a shortcode,
/// which has no title to show.
fn entry_score(entry: &EmojiData, matcher: &ui::Matcher) -> Option<u32> {
    if entry.shortcodes.is_empty() {
        return None;
    }
    // Each shortcode on its own: joined, the words of a query could
    // fall into two shortcodes and earn the bonus that only a typed
    // shortcode deserves.
    let by_shortcode = entry
        .shortcodes
        .iter()
        .filter_map(|code| matcher.score(&[code]))
        .max()
        .map(|score| score + SHORTCODE_SCORE_BONUS);
    by_shortcode.or_else(|| matcher.score(&entry.words))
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
    /// The shortcode a cell and the caption show: the one that matches
    /// best, the earlier one on a tie, so the first for a blank query and
    /// for an entry its words found.
    fn shown_shortcode(&self, matcher: &ui::Matcher) -> &str {
        self.shortcodes
            .iter()
            .enumerate()
            .max_by_key(|&(position, code)| (matcher.score(&[code]), Reverse(position)))
            .map_or("", |(_, code)| code.as_str())
    }

    /// The shown shortcode between colons.
    fn title(&self, matcher: &ui::Matcher) -> String {
        format!(":{}:", self.shown_shortcode(matcher))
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

/// The entries the grid shows for `matcher`'s query, by index into the
/// catalogue, best first. An emoji's frecency score adds to its match
/// score, as the host adds it to search rows, so the emoji the user picks
/// rise. Entries of equal score keep the catalogue's order.
fn find(catalogue: &Catalogue, matcher: &ui::Matcher) -> Vec<usize> {
    let used = used_emoji(catalogue);
    if matcher.is_blank() {
        return browse(catalogue, &used);
    }
    let frecency: HashMap<&str, u32> = used
        .iter()
        .map(|&(index, score)| (catalogue.entries[index].emoji.as_str(), score))
        .collect();
    let hits = matcher.rank(&catalogue.entries, |entry| {
        let bonus = frecency.get(entry.emoji.as_str()).copied().unwrap_or(0);
        Some(entry_score(entry, matcher)?.saturating_add(bonus))
    });
    hits.into_iter().map(|hit| hit.index).collect()
}

/// The empty query: the used emoji once there are enough of them, else
/// every emoji with a shortcode in the browse order.
fn browse(catalogue: &Catalogue, used: &[(usize, u32)]) -> Vec<usize> {
    if used.len() >= MIN_FRECENCY_ITEMS {
        return used.iter().map(|&(index, _)| index).collect();
    }
    catalogue
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.shortcodes.is_empty())
        .map(|(index, _)| index)
        .collect()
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
    /// The matcher of the query the grid shows. The grid's cell source and
    /// the caption ask it which shortcode to show and what to light.
    matcher: Arc<ui::Matcher>,
    /// The entries of the grid, by index into the catalogue. Shared with
    /// the grid's cell source, which builds the cells of the excerpt.
    matches: Arc<[usize]>,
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
        let matcher = Arc::new(ui::Matcher::new(&request.query));
        let view = PickerView {
            matches: find(&catalogue, &matcher).into(),
            catalogue,
            matcher,
            selected: None,
        };
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &EmojiPickerPlugin, event: Event<PickerMsg>) -> Cmd<PickerMsg> {
        match event {
            Event::Query(query) => {
                self.matcher = Arc::new(ui::Matcher::new(&query));
                self.matches = find(&self.catalogue, &self.matcher).into();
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
        let Some(named) = self.captioned() else {
            return filling_column(vec![ui::empty_state(ui::EmptyState::new("No emoji match"))]);
        };
        // Every match goes in as a source; the SDK asks it for the cells of
        // the excerpt the host asks for. The grid is the view's only stop,
        // so it takes the search field's arrows, all four while it has more
        // than one column.
        let (catalogue, matcher, matches) = (
            Arc::clone(&self.catalogue),
            Arc::clone(&self.matcher),
            Arc::clone(&self.matches),
        );
        let cells = ui::RowSource::new(matches.len(), move |range: Range<usize>| {
            matches[range]
                .iter()
                .map(|&index| cell(&catalogue.entries[index], &matcher))
                .collect()
        });
        let grid = ui::grid(ui::Grid::new("emoji", "Emoji", MIN_CELL_WIDTH, 1.0, cells));
        filling_column(vec![grid_pane(grid), caption(named, &self.matcher)])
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
    fn captioned(&self) -> Option<&EmojiData> {
        let entries = &self.catalogue.entries;
        let mut shown = self.matches.iter().map(|&index| &entries[index]);
        let selected = self
            .selected
            .as_deref()
            .and_then(|key| shown.clone().find(|entry| entry.emoji == key));
        selected.or_else(|| shown.next())
    }
}

/// `parts` one above the other in a column that takes the view's height,
/// which is at most the view area. The kit's `column` is only as tall as
/// its content, and a grid takes its height from its parent.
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
/// then its name muted. Each lights the letters the query matches in it
/// on its own. The grid has no room for a name in its cells, and the line
/// stays in sight however far the grid scrolls.
fn caption(entry: &EmojiData, matcher: &ui::Matcher) -> ui::Primitive<PickerMsg> {
    let line = |text: &str, color: Color| {
        let text = ui::Block::sanitized(text);
        ui::Primitive::from(TextProps {
            highlights: matcher.highlights(text.as_str()),
            text,
            size: TextSize::Base,
            color,
            max_lines: Some(1),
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
            line(&entry.title(matcher), Color::Text),
            line(&entry.label, Color::TextMuted),
        ],
        ..DivProps::default()
    })
}

/// A cell: the emoji in the middle of a frame whose edge turns to the
/// accent while the cell is selected. Its label, the shortcode, is what
/// a screen reader says. Enter (the primary slot), a click and Cmd+C (the
/// copy slot) copy the emoji.
fn cell(entry: &EmojiData, matcher: &ui::Matcher) -> ui::Primitive<PickerMsg> {
    let title = entry.title(matcher);
    let copy = PickerMsg::Copy(entry.emoji.clone());
    let emoji = ui::Primitive::from(IconProps {
        icon: Icon::Emoji(entry.emoji.clone()),
        size: IconSize::Xl,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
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
                border: Some(Color::Clear),
                border_width: Some(2.0),
                radius: Some(Radius::Lg),
                ..Style::default()
            },
            selected: Some(Style {
                border: Some(Color::Accent(Step::of(9))),
                ..Style::default()
            }),
            ..Look::default()
        },
        children: vec![emoji],
        ..DivProps::default()
    });
    ui::Primitive::from(ActionableProps {
        key: entry.emoji.as_str().into(),
        label: title.as_str().into(),
        actions: Actions::new()
            .primary("Copy to Clipboard", copy.clone())
            .copy(copy),
        disabled: false,
        // The shortcode goes into the search field while the cell is
        // selected, so it can be kept or edited. An emoji without one has
        // nothing to show.
        query_preview: (!entry.shortcodes.is_empty()).then(|| title.into()),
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
