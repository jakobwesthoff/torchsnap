// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::GadgetViews;
use torchsnap_gadget_sdk::frecency::FrecencyItem;
use torchsnap_gadget_sdk::limits::LIST_ITEMS;
use torchsnap_gadget_sdk::testing::{self, Fakes, TestSession};
use torchsnap_gadget_sdk::ui::{Aspect, CellSize, CollectionLayout};

fn started() -> testing::TestGadget<EmojiPickerPlugin> {
    testing::start::<EmojiPickerPlugin>().expect("the emoji picker starts")
}

/// A picker session opened on `query`, as typing ":" and the query
/// opens it.
fn picker(gadget: &testing::TestGadget<EmojiPickerPlugin>, query: &str) -> TestSession<PickerView> {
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
    FrecencyItem::new(id, score)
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
