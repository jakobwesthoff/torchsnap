// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Emoji Picker Gadget (WASM)
//
// Typing ":" opens the picker view: a grid of emoji the user
// moves through with the arrows, the selected emoji's
// shortcode and name below it. What is typed after ":"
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
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

/// The gadget holds the parsed catalogue, which every session of the
/// picker shares. It is parsed again at every start: the host releases
/// the component when the gadget is switched off, so nothing carries over
/// to keep.
struct EmojiPickerPlugin {
    catalogue: Rc<Catalogue>,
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
    if used.len() >= FRECENCY_MIN_ITEMS {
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

/// One session of the picker: the cells for what is typed after ":". It
/// filters the catalogue itself and subscribes to nothing, so moving
/// through the grid never calls the gadget; the host shows the selected
/// cell's title and subtitle below the grid.
struct PickerView {
    catalogue: Rc<Catalogue>,
    matches: Vec<Found>,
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
        let catalogue = Rc::clone(&picker.catalogue);
        let matches = find(&catalogue, &request.query);
        Ok((PickerView { catalogue, matches }, Cmd::none()))
    }

    fn update(&mut self, _: &EmojiPickerPlugin, event: Event<PickerMsg>) -> Cmd<PickerMsg> {
        match event {
            Event::Query(query) => {
                self.matches = find(&self.catalogue, &query);
                Cmd::none()
            }
            Event::Msg(PickerMsg::Copy(emoji)) => match clipboard::write_text(&emoji) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("write emoji to clipboard: {error}")),
            },
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<PickerMsg> {
        let entries = &self.catalogue.entries;
        // Every match goes in; the slicer builds only the cells of the
        // window the host asks for.
        ui::grid("Emoji", ui::CellSize::Small, ui::Aspect::Square)
            .items(
                &self.matches,
                |found| entries[found.index].emoji.as_str(),
                |found| cell(entries, found),
            )
            .empty(ui::empty("No emoji match"))
            .into()
    }
}

/// A cell shows its emoji as the icon, scaled by the grid's size class.
/// Enter (the primary slot), a click and Cmd+C (the copy slot) copy it.
fn cell(entries: &[EmojiData], found: &Found) -> ui::Item<PickerMsg> {
    let entry = &entries[found.index];
    let copy = PickerMsg::Copy(entry.emoji.clone());
    ui::item(entry.emoji.as_str(), entry.title(found.shortcode))
        .subtitle(entry.label.as_str())
        .icon(Icon::Emoji(entry.emoji.clone()))
        .title_highlights(found.title_highlights.clone())
        .subtitle_highlights(found.subtitle_highlights.clone())
        .primary("Copy to Clipboard", copy.clone())
        .copy(Action::new(copy))
}

// =========================================================
// The gadget
// =========================================================

impl Gadget for EmojiPickerPlugin {
    // Every action belongs to a cell of the view.
    type Msg = Never;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Never>), String> {
        let catalogue = Rc::new(Catalogue::new(parse_emoji_data()));
        info!("Emoji picker enabled");
        Ok((EmojiPickerPlugin { catalogue }, Cmd::none()))
    }

    fn stop(self) {
        info!("Emoji picker disabled");
    }

    // `search` keeps its default: ":" belongs to the view, and the picker
    // has no rows without it.
}

#[cfg(test)]
mod tests {
    use super::*;

    use torchsnap_gadget_sdk::GadgetViews;
    use torchsnap_gadget_sdk::limits::LIST_ITEMS;
    use torchsnap_gadget_sdk::testing::{self, Fakes, TestSession};
    use torchsnap_gadget_sdk::torchsnap::host::frecency::FrecencyItem;
    use torchsnap_gadget_sdk::ui::{Aspect, CellSize, CollectionLayout};

    fn started() -> testing::TestGadget<EmojiPickerPlugin> {
        testing::start::<EmojiPickerPlugin>().expect("the emoji picker starts")
    }

    /// A picker session opened on `query`, as typing ":" and the query
    /// opens it.
    fn picker(
        gadget: &testing::TestGadget<EmojiPickerPlugin>,
        query: &str,
    ) -> TestSession<PickerView> {
        testing::open::<PickerView>(gadget, OpenRequest::new(query)).expect("the picker opens")
    }

    fn keys(session: &TestSession<PickerView>) -> Vec<String> {
        session.item_keys().into_iter().map(str::to_owned).collect()
    }

    fn total(session: &TestSession<PickerView>) -> usize {
        session
            .collection()
            .expect("the picker shows a grid")
            .total() as usize
    }

    fn used(id: &str, score: u32) -> FrecencyItem {
        FrecencyItem {
            key: id.to_owned(),
            score,
            props: Vec::new(),
        }
    }

    /// The emoji of every entry with a shortcode, in the browse order.
    fn browse_order(gadget: &mut testing::TestGadget<EmojiPickerPlugin>) -> Vec<String> {
        testing::with_gadget(gadget, |picker| {
            picker
                .catalogue
                .entries
                .iter()
                .filter(|entry| !entry.shortcodes.is_empty())
                .map(|entry| entry.emoji.clone())
                .collect()
        })
    }

    // ----- the catalogue ---------------------------------------

    #[test]
    fn start_parses_the_embedded_catalogue() {
        let mut gadget = started();
        let count = testing::with_gadget(&mut gadget, |picker| picker.catalogue.entries.len());
        assert!(count > 1_000, "{count} entries");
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

    // Entries without shortcodes never reach the grid, so a grouped
    // emoji without them is unreachable.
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

    // ----- the prefix and the view -----------------------------

    #[test]
    fn the_colon_belongs_to_the_picker_view_and_no_search_runs_behind_it() {
        assert!(<EmojiPickerPlugin as Gadget>::PREFIXES.is_empty());
        let views = EmojiPickerPlugin::views();
        assert_eq!(views.len(), 1);
        assert_eq!(
            (
                views[0].name.as_str(),
                views[0].prefix.as_deref(),
                views[0].record_frecency
            ),
            ("picker", Some(":"), true)
        );
        let gadget = started();
        assert!(
            testing::query_with_prefix(&gadget, ":", "crab")
                .0
                .is_nothing()
        );
        assert!(testing::query(&gadget, "crab").0.is_nothing());
    }

    #[test]
    fn the_picker_opens_on_a_grid_of_every_emoji_with_a_shortcode() {
        let mut gadget = started();
        Fakes::current().set_frecency(false, Vec::new());
        let expected = browse_order(&mut gadget);

        let session = picker(&gadget, "");

        let grid = session.collection().expect("the picker shows a grid");
        assert_eq!(grid.label(), "Emoji");
        assert_eq!(
            grid.layout(),
            CollectionLayout::Grid(CellSize::Small, Aspect::Square)
        );
        assert_eq!(grid.total() as usize, expected.len());
        assert_eq!(grid.offset(), 0);
        let shown = keys(&session);
        assert!(!shown.is_empty());
        assert_eq!(shown, expected[..shown.len()]);
    }

    #[test]
    fn typing_crab_puts_the_crab_first_with_its_shortcode_lit() {
        let gadget = started();
        let mut session = picker(&gadget, "");
        let _ = session.query("crab");

        let first = session.items()[0];
        assert_eq!(first.key(), "🦀");
        assert_eq!(first.title(), ":crab:");
        assert_eq!(first.title_highlights(), [1, 2, 3, 4]);
        assert_eq!(first.subtitle(), Some("crab"));
    }

    #[test]
    fn opening_with_a_query_shows_its_matches_at_once() {
        let gadget = started();
        let session = picker(&gadget, "crab");
        assert_eq!(session.item_keys().first(), Some(&"🦀"));
    }

    // ----- frecency --------------------------------------------

    #[test]
    fn the_empty_query_lists_the_recent_emoji_in_frecency_order() {
        let gadget = started();
        Fakes::current().set_frecency(
            true,
            vec![used("view:picker:🚀", 9), used("view:picker:🦀", 5)],
        );
        let session = picker(&gadget, "");
        assert_eq!(keys(&session), ["🚀", "🦀"]);
        assert_eq!(total(&session), 2);
    }

    #[test]
    fn a_bare_id_from_the_search_rows_counts_with_the_view_id() {
        let gadget = started();
        Fakes::current().set_frecency(
            true,
            vec![
                used("view:picker:🚀", 9),
                used("🦀", 5),
                used("view:picker:🦀", 6),
            ],
        );
        let session = picker(&gadget, "");
        assert_eq!(
            keys(&session),
            ["🦀", "🚀"],
            "11 for the crab, 9 for the rocket"
        );
    }

    #[test]
    fn frecency_ids_of_no_catalogue_emoji_are_skipped() {
        let gadget = started();
        Fakes::current().set_frecency(
            true,
            vec![
                used("view:other:🚀", 9),
                used("nonsense", 8),
                used("view:picker:🦀", 5),
                used("view:picker:🚀", 4),
            ],
        );
        let session = picker(&gadget, "");
        assert_eq!(keys(&session), ["🦀", "🚀"]);
    }

    #[test]
    fn too_little_frecency_history_falls_back_to_the_browse_order() {
        let mut gadget = started();
        Fakes::current().set_frecency(true, vec![used("view:picker:🚀", 9)]);
        let expected = browse_order(&mut gadget);
        let session = picker(&gadget, "");
        assert_eq!(total(&session), expected.len());
        assert_eq!(keys(&session), expected[..keys(&session).len()]);
    }

    #[test]
    fn a_host_without_frecency_gets_the_browse_order() {
        let mut gadget = started();
        Fakes::current().set_frecency(
            false,
            vec![used("view:picker:🚀", 9), used("view:picker:🦀", 5)],
        );
        let expected = browse_order(&mut gadget);
        let session = picker(&gadget, "");
        assert_eq!(total(&session), expected.len());
    }

    #[test]
    fn a_query_the_matcher_reads_as_empty_shows_the_recent_emoji() {
        let gadget = started();
        Fakes::current().set_frecency(
            true,
            vec![used("view:picker:🚀", 9), used("view:picker:🦀", 5)],
        );
        let mut session = picker(&gadget, "");
        for query in ["   ", "^", "!"] {
            let _ = session.query(query);
            assert_eq!(keys(&session), ["🚀", "🦀"], "for {query:?}");
        }
    }

    #[test]
    fn a_used_emoji_rises_for_a_typed_query() {
        let gadget = started();
        let session = picker(&gadget, "grinning");
        assert_eq!(
            session.item_keys().first(),
            Some(&"😀"),
            "the shortcode `grinning` matches best"
        );
        session.close();

        Fakes::current().set_frecency(true, vec![used("view:picker:😄", 500)]);
        let session = picker(&gadget, "grinning");
        assert_eq!(
            session.item_keys().first(),
            Some(&"😄"),
            "the used emoji comes first"
        );
    }

    // ----- copying ---------------------------------------------

    #[test]
    fn running_a_cell_copies_its_emoji_and_dismisses() {
        let gadget = started();
        let mut session = picker(&gadget, "crab");
        let cmd = session.run_slot("🦀", Slot::Primary);
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("🦀"));
    }

    #[test]
    fn cmd_c_on_a_cell_copies_its_emoji_too() {
        let gadget = started();
        let mut session = picker(&gadget, "crab");
        let cmd = session.run_slot("🦀", Slot::Copy);
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("🦀"));
    }

    #[test]
    fn a_failing_clipboard_shows_the_error_and_writes_no_error_record() {
        let gadget = started();
        let mut session = picker(&gadget, "crab");
        Fakes::current().fail_clipboard(true);
        let cmd = session.run_slot("🦀", Slot::Primary);
        match cmd.effects().as_slice() {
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
    fn a_query_without_matches_shows_the_empty_state() {
        let gadget = started();
        let mut session = picker(&gadget, "");
        let _ = session.query("zzqqxxj");
        assert_eq!(session.outline(), ["option \"No emoji match\" 1 of 1"]);
    }

    // ----- what reaches the host -------------------------------

    #[test]
    fn a_one_letter_query_sends_the_best_scoring_matches_first() {
        let mut gadget = started();
        // Every score the query earns, by emoji, of the entries a cell can
        // show (an entry needs a shortcode for its title).
        let scores: HashMap<String, u32> = testing::with_gadget(&mut gadget, |picker| {
            let entries = &picker.catalogue.entries;
            match_entries("a", entries)
                .expect("\"a\" asks for something")
                .into_iter()
                .map(|(index, found)| (entries[index].emoji.clone(), found.score))
                .collect()
        });
        let mut best: Vec<u32> = scores.values().copied().collect();
        best.sort_unstable_by_key(|&score| Reverse(score));
        assert!(best.len() > LIST_ITEMS, "{} matches", best.len());

        let mut session = picker(&gadget, "");
        let _ = session.query("a");
        let _ = session.scroll_to(0, LIST_ITEMS as u32);

        assert_eq!(total(&session), best.len());
        let sent: Vec<u32> = session.item_keys().iter().map(|key| scores[*key]).collect();
        assert_eq!(sent.len(), LIST_ITEMS, "one window of the host's size");
        assert_eq!(
            sent,
            best[..LIST_ITEMS],
            "the first window holds the best-scoring matches, best first"
        );
    }

    #[test]
    fn every_emoji_of_the_browse_grid_reaches_the_host_under_its_own_key() {
        let mut gadget = started();
        Fakes::current().set_frecency(false, Vec::new());
        let expected = browse_order(&mut gadget);
        let mut session = picker(&gadget, "");

        let mut collected: Vec<String> = Vec::new();
        while collected.len() < expected.len() {
            let _ = session.scroll_to(collected.len() as u32, LIST_ITEMS as u32);
            // The slicer moves a window that would run past the end back
            // to end there, so it can start before what is collected.
            let offset = session.collection().expect("the grid").offset() as usize;
            let before = collected.len();
            collected.extend(keys(&session).into_iter().skip(before - offset));
            assert!(
                collected.len() > before,
                "the window at {before} adds nothing"
            );
        }
        assert_eq!(collected, expected);
    }

    // ----- titles and highlights -------------------------------

    /// The title and the highlights of the cell for `emoji` under
    /// `query`.
    fn cell_for(query: &str, emoji: &str) -> (String, Vec<u32>, Vec<u32>) {
        let gadget = started();
        let session = picker(&gadget, query);
        let found = session
            .items()
            .into_iter()
            .find(|item| item.key() == emoji)
            .unwrap_or_else(|| panic!("{query:?} finds {emoji}"));
        (
            found.title().to_owned(),
            found.title_highlights().to_vec(),
            found.subtitle_highlights().to_vec(),
        )
    }

    #[test]
    fn the_matching_shortcode_is_the_title() {
        assert_eq!(cell_for("grinning_face", "😀").0, ":grinning_face:");
        assert_eq!(cell_for("thumbsup", "👍").0, ":thumbsup:");
    }

    #[test]
    fn a_shortcode_match_lights_the_shortcode_after_the_colon() {
        assert_eq!(
            cell_for("pizza", "🍕"),
            (":pizza:".to_owned(), vec![1, 2, 3, 4, 5], Vec::new())
        );
    }

    #[test]
    fn a_match_spread_over_name_and_keywords_lights_nothing() {
        // "pizza" finds the face with spiral eyes only through its name
        // and its keywords together. Only the name shows, so no letter of
        // it lights.
        let (_, title, subtitle) = cell_for("pizza", "😵\u{200d}💫");
        assert_eq!((title, subtitle), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_shortcode_match_ranks_above_a_tag_match() {
        let gadget = started();
        let session = picker(&gadget, "cancer");
        let shown = keys(&session);
        let position = |emoji: &str| {
            shown
                .iter()
                .position(|key| key == emoji)
                .unwrap_or_else(|| panic!("\"cancer\" finds {emoji}"))
        };
        assert!(position("♋") < position("🦀"), "{shown:?}");
    }
}
