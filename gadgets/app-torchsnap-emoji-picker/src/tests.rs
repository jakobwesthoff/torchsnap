// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::GadgetViews;
use torchsnap_gadget_sdk::frecency::FrecencyItem;
use torchsnap_gadget_sdk::limits::MAX_LIST_ITEMS;
use torchsnap_gadget_sdk::testing::{self, Fakes, TestSession};
use torchsnap_gadget_sdk::ui::primitives::VirtualGridProps;

/// A tree as the host takes it: every command the JSON the SDK sends.
type Tree = ui::Primitive<String>;

fn started() -> testing::TestGadget<EmojiPickerPlugin> {
    testing::start::<EmojiPickerPlugin>().expect("the emoji picker starts")
}

/// A picker session opened on `query`, as typing ":" and the query
/// opens it.
fn picker(gadget: &testing::TestGadget<EmojiPickerPlugin>, query: &str) -> TestSession<PickerView> {
    testing::open::<PickerView>(gadget, OpenRequest::new(query)).expect("the picker opens")
}

fn keys(session: &TestSession<PickerView>) -> Vec<String> {
    session.item_keys()
}

fn total(session: &TestSession<PickerView>) -> usize {
    session
        .collection("emoji")
        .expect("the picker shows a grid")
        .total as usize
}

/// The children of the view's root: the grid's pane over the caption,
/// or the empty state.
fn parts(tree: &Tree) -> &[Tree] {
    let ui::Primitive::Div(root) = tree else {
        panic!("the view's root is a column, got {tree:?}");
    };
    &root.children
}

/// The grid of the view.
fn grid_of(tree: &Tree) -> &VirtualGridProps<Tree> {
    fn find(node: &Tree) -> Option<&VirtualGridProps<Tree>> {
        match node {
            ui::Primitive::VirtualGrid(grid) => Some(grid),
            ui::Primitive::Div(div) => div.children.iter().find_map(find),
            _ => None,
        }
    }
    find(tree).expect("the picker shows a grid")
}

/// A line of the caption: its text, its size and colour and its
/// highlights.
#[derive(Debug, PartialEq)]
struct CaptionText {
    text: String,
    size: TextSize,
    color: Color,
    highlights: Vec<u32>,
}

/// The caption under the grid: the shortcode, then the name.
fn caption_of(session: &TestSession<PickerView>) -> (CaptionText, CaptionText) {
    let parts = parts(session.tree());
    let [_, ui::Primitive::Div(caption)] = parts else {
        panic!("the grid's pane over the caption, got {parts:?}");
    };
    let line = |node: &Tree| {
        let ui::Primitive::Text(text) = node else {
            panic!("a line of the caption is a text, got {node:?}");
        };
        assert_eq!(text.max_lines, Some(1), "a caption line stays one line");
        CaptionText {
            text: text.text.as_str().to_owned(),
            size: text.size,
            color: text.color,
            highlights: text.highlights.clone(),
        }
    };
    let [title, name] = &caption.children[..] else {
        panic!("the caption is the shortcode and the name, got {caption:?}");
    };
    (line(title), line(name))
}

/// The caption: `base` lines, its shortcode in the text colour, its name
/// in the muted one.
fn caption(
    title: &str,
    title_highlights: Vec<u32>,
    name: &str,
    name_highlights: Vec<u32>,
) -> (CaptionText, CaptionText) {
    (
        CaptionText {
            text: title.to_owned(),
            size: TextSize::Base,
            color: Color::Text,
            highlights: title_highlights,
        },
        CaptionText {
            text: name.to_owned(),
            size: TextSize::Base,
            color: Color::TextMuted,
            highlights: name_highlights,
        },
    )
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
/// Every emoji of the catalogue is one an `icon` may show, as the host
/// checks it: one grapheme cluster of clean text (F5).
#[test]
fn every_catalogue_emoji_passes_the_host_s_icon_check() {
    let entries = parse_emoji_data();
    for chunk in entries.chunks(256) {
        let icons: Vec<Tree> = chunk
            .iter()
            .map(|entry| {
                ui::Primitive::from(IconProps {
                    icon: Icon::Emoji(entry.emoji.clone()),
                    size: IconSize::Xl,
                    color: Color::Text,
                    color_in: Default::default(),
                    label: None,
                })
            })
            .collect();
        let tree: Tree = ui::Primitive::from(DivProps {
            children: icons,
            ..DivProps::default()
        });
        let wire = torchsnap_gadget_ui::wire::TreeJson::from_json(
            serde_json::to_string(&tree).expect("the tree writes"),
        );
        if let Err(refusal) =
            <Tree as testing::FromWire>::from_wire(&wire, testing::Root::View, &testing::Caps::HOST)
        {
            panic!("{refusal}");
        }
    }
}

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

    let grid = session
        .collection("emoji")
        .expect("the picker shows a grid");
    assert_eq!(grid.total as usize, expected.len());
    assert_eq!(grid.offset, 0);
    let shown = keys(&session);
    assert!(!shown.is_empty());
    assert_eq!(shown, expected[..shown.len()]);
}

#[test]
fn typing_crab_puts_the_crab_first_and_names_it_in_the_caption_with_both_texts_lit() {
    let gadget = started();
    let mut session = picker(&gadget, "");
    let _ = session.query("crab");

    assert_eq!(session.item_keys()[0], "🦀");
    assert_eq!(session.item_titles()[0], ":crab:");
    // The name lights whenever it holds the query on its own, also when a
    // shortcode is what found the emoji.
    assert_eq!(
        caption_of(&session),
        caption(":crab:", vec![1, 2, 3, 4], "crab", vec![0, 1, 2, 3])
    );
}

#[test]
fn opening_with_a_query_shows_its_matches_at_once() {
    let gadget = started();
    let session = picker(&gadget, "crab");
    assert_eq!(session.item_keys().first().map(String::as_str), Some("🦀"));
}

// ----- the grid and its caption ----------------------------

#[test]
fn the_grid_is_the_views_only_stop_so_it_takes_all_four_arrows() {
    let gadget = started();
    let session = picker(&gadget, "");

    let grid = grid_of(session.tree());
    assert_eq!(grid.key, "emoji");
    assert_eq!(grid.label.as_str(), "Emoji");
    // Ten square cells across the launcher's 656 points, so the grid has
    // more than one column and takes Left and Right as well.
    assert_eq!((grid.min_cell_width, grid.aspect), (64.0, 1.0));
    // Every actionable is a cell: no stop outside the grid takes the
    // search field's arrows first.
    assert_eq!(session.stop_keys(), session.item_keys());
}

#[test]
fn a_cell_is_its_emoji_in_a_frame_that_marks_the_selection() {
    let gadget = started();
    let session = picker(&gadget, "crab");

    let copy = serde_json::to_string(&PickerMsg::Copy("🦀".into())).expect("encodes");
    let emoji = ui::Primitive::from(IconProps {
        icon: Icon::Emoji("🦀".into()),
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
    let cell = ui::Primitive::from(ActionableProps {
        key: "🦀".into(),
        label: ":crab:".into(),
        actions: Actions::new()
            .primary("Copy to Clipboard", copy.clone())
            .copy(copy),
        disabled: false,
        query_preview: Some(":crab:".into()),
        child: frame,
    });
    assert_eq!(grid_of(session.tree()).cells.built()[0], cell);
}

#[test]
fn the_picker_listens_to_the_selection() {
    let gadget = started();
    let session = picker(&gadget, "");
    assert_eq!(session.subscriptions(), [Sub::selection()]);
}

#[test]
fn the_caption_names_the_cell_the_selection_rests_on() {
    let gadget = started();
    Fakes::current().set_frecency(
        true,
        vec![used("view:picker:🚀", 9), used("view:picker:🦀", 5)],
    );
    let mut session = picker(&gadget, "");
    assert_eq!(caption_of(&session).0.text, ":rocket:", "the first cell");

    let _ = session.select(Some("🦀"));

    assert_eq!(
        caption_of(&session),
        caption(":crab:", vec![], "crab", vec![])
    );
}

#[test]
fn after_a_query_the_caption_names_the_first_match() {
    let gadget = started();
    let mut session = picker(&gadget, "");
    let _ = session.select(Some("🚀"));

    let _ = session.query("crab");

    assert_eq!(caption_of(&session).0.text, ":crab:");
}

#[test]
fn a_selection_the_grid_does_not_hold_leaves_the_caption_on_the_first_match() {
    let gadget = started();
    let mut session = picker(&gadget, "crab");

    let _ = session.select(Some("not an emoji"));

    assert_eq!(caption_of(&session).0.text, ":crab:");
}

#[test]
fn a_name_match_is_lit_in_the_caption_name_and_not_in_the_shortcode() {
    let mut gadget = started();
    // The first emoji `spiral` finds through its name: none of its
    // shortcodes holds the word.
    let (emoji, label) = testing::with_gadget(&mut gadget, |picker| {
        let matcher = ui::Matcher::new("spiral");
        let entry = picker
            .catalogue
            .entries
            .iter()
            .find(|entry| {
                matcher.score(&[&entry.label]).is_some()
                    && entry
                        .shortcodes
                        .iter()
                        .all(|code| matcher.score(&[code]).is_none())
            })
            .expect("an emoji whose name alone holds \"spiral\"");
        (entry.emoji.clone(), entry.label.clone())
    });
    let at = label.find("spiral").expect("the name holds the word") as u32;
    let mut session = picker(&gadget, "spiral");

    let _ = session.select(Some(&emoji));

    let (title, name) = caption_of(&session);
    assert_eq!(title.highlights, Vec::<u32>::new());
    assert_eq!(name.text, label);
    assert_eq!(name.highlights, (at..at + 6).collect::<Vec<u32>>());
}

#[test]
fn the_grid_takes_the_room_above_the_caption() {
    let gadget = started();
    let session = picker(&gadget, "");

    let ui::Primitive::Div(root) = session.tree() else {
        panic!("the view's root is a column");
    };
    assert_eq!(root.sizing.grow, 1.0, "the view fills the launcher");
    let ui::Primitive::Div(pane) = &root.children[0] else {
        panic!("the grid stands in a pane");
    };
    assert_eq!(
        (pane.sizing.grow, pane.sizing.min.height),
        (1.0, ui::Size::Points(0.0))
    );
    assert!(matches!(pane.children[..], [ui::Primitive::VirtualGrid(_)]));
    let ui::Primitive::Div(caption) = &root.children[1] else {
        panic!("the caption is a row");
    };
    // The host sets `base` text on a 20 point line, so the row leaves 4
    // points above and below it.
    assert_eq!(caption.sizing.size.height, ui::Size::Points(28.0));
    assert_eq!(caption.sizing.shrink, 0.0, "the grid gives way, not it");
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
fn a_query_of_only_a_negative_word_keeps_every_emoji_without_it() {
    let mut gadget = started();
    Fakes::current().set_frecency(false, Vec::new());
    let expected = browse_order(&mut gadget);
    let session = picker(&gadget, "!zzzzqq");
    assert_eq!(total(&session), expected.len());
    assert_eq!(keys(&session), expected[..keys(&session).len()]);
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
        session.item_keys().first().map(String::as_str),
        Some("😀"),
        "the shortcode `grinning` matches best"
    );
    session.close();

    Fakes::current().set_frecency(true, vec![used("view:picker:😄", 500)]);
    let session = picker(&gadget, "grinning");
    assert_eq!(
        session.item_keys().first().map(String::as_str),
        Some("😄"),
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
    let empty = ui::empty_state(ui::EmptyState::new("No emoji match"));
    assert_eq!(parts(session.tree()), [empty], "no grid and no caption");
}

// ----- what reaches the host -------------------------------

#[test]
fn a_one_letter_query_sends_the_best_scoring_matches_first() {
    let mut gadget = started();
    // Every score the query earns, by emoji, of the entries a cell can
    // show (an entry needs a shortcode for its title).
    let scores: HashMap<String, u32> = testing::with_gadget(&mut gadget, |picker| {
        let matcher = ui::Matcher::new("a");
        picker
            .catalogue
            .entries
            .iter()
            .filter_map(|entry| Some((entry.emoji.clone(), entry_score(entry, &matcher)?)))
            .collect()
    });
    let mut best: Vec<u32> = scores.values().copied().collect();
    best.sort_unstable_by_key(|&score| Reverse(score));
    assert!(best.len() > MAX_LIST_ITEMS, "{} matches", best.len());

    let mut session = picker(&gadget, "");
    let _ = session.query("a");
    let _ = session.scroll_to("emoji", 0, MAX_LIST_ITEMS as u32);

    assert_eq!(total(&session), best.len());
    let sent: Vec<u32> = session.item_keys().iter().map(|key| scores[key]).collect();
    // The excerpt holds as many cells as its node budget takes.
    assert!(sent.len() > 100, "{} cells sent", sent.len());
    assert_eq!(
        sent,
        best[..sent.len()],
        "the first excerpt holds the best-scoring matches, best first"
    );
}

#[test]
fn every_emoji_of_the_browse_grid_reaches_the_host_under_its_own_key() {
    let mut gadget = started();
    Fakes::current().set_frecency(false, Vec::new());
    let expected = browse_order(&mut gadget);
    let mut session = picker(&gadget, "");

    // Each ask is the most the host asks for at once; an excerpt holds
    // fewer cells, as many as its node budget takes.
    let mut collected: Vec<String> = Vec::new();
    while collected.len() < expected.len() {
        let _ = session.scroll_to("emoji", collected.len() as u32, MAX_LIST_ITEMS as u32);
        // The SDK moves an excerpt that would run past the end back to end
        // there, so it can start before what is collected.
        let offset = session.collection("emoji").expect("the grid").offset as usize;
        let before = collected.len();
        collected.extend(keys(&session).into_iter().skip(before - offset));
        assert!(
            collected.len() > before,
            "the excerpt at {before} adds nothing"
        );
    }
    assert_eq!(collected, expected);
}

// ----- titles and highlights -------------------------------

/// The caption's shortcode and the highlights of shortcode and name, with
/// the selection on `emoji` under `query`.
fn cell_for(query: &str, emoji: &str) -> (String, Vec<u32>, Vec<u32>) {
    let mut gadget = started();
    let label = testing::with_gadget(&mut gadget, |picker| {
        let index = picker.catalogue.by_emoji[emoji];
        picker.catalogue.entries[index].label.clone()
    });
    let mut session = picker(&gadget, query);
    let _ = session.select(Some(emoji));
    let (title, name) = caption_of(&session);
    assert_eq!(name.text, label, "{query:?} finds {emoji}");
    (title.text, title.highlights, name.highlights)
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
        (
            ":pizza:".to_owned(),
            vec![1, 2, 3, 4, 5],
            vec![0, 1, 2, 3, 4]
        )
    );
}

#[test]
fn a_match_spread_over_name_and_tags_lights_nothing() {
    // "pizza" finds the face with spiral eyes only through its name
    // and its tags together. Neither the name nor a shortcode holds it
    // alone, so no letter lights.
    let (title, lit_title, lit_name) = cell_for("pizza", "😵\u{200d}💫");
    assert_eq!(
        (title.as_str(), lit_title, lit_name),
        (":face_with_spiral_eyes:", Vec::new(), Vec::new())
    );
}

#[test]
fn the_shortcode_that_matches_best_is_the_title_and_the_first_one_on_a_tie() {
    let entry = emoji_with(&["grinning", "grinning_face"], "grinning face", &[]);
    assert_eq!(entry.title(&ui::Matcher::new("face")), ":grinning_face:");
    assert_eq!(entry.title(&ui::Matcher::new("grin")), ":grinning:");
    // A blank query and a query no shortcode holds show the first one.
    assert_eq!(entry.title(&ui::Matcher::new("")), ":grinning:");
    assert_eq!(entry.title(&ui::Matcher::new("smile")), ":grinning:");
}

/// An entry of the catalogue, as the parsing builds one.
fn emoji_with(shortcodes: &[&str], label: &str, tags: &[&str]) -> EmojiData {
    EmojiData::new(
        "🙂".to_owned(),
        label.to_owned(),
        shortcodes.iter().map(|code| (*code).to_owned()).collect(),
        tags.iter().map(|tag| (*tag).to_owned()).collect(),
        Some(0),
        Some(0),
    )
}

#[test]
fn the_words_of_an_entry_are_its_name_then_its_tags() {
    let entry = emoji_with(&["crab"], "crab", &["cancer", "zodiac"]);
    assert_eq!(entry.words, ["crab", "cancer", "zodiac"]);
}

#[test]
fn a_tag_that_holds_the_query_scores_one_point_below_a_name_that_holds_it() {
    // The name is the first of an entry's words, and `ui::Matcher` ranks
    // the first text above a later one that matches alike.
    let by_tag = emoji_with(&["x"], "crab", &["cancer"]);
    let by_name = emoji_with(&["y"], "cancer", &["crab"]);
    let matcher = ui::Matcher::new("canc");
    let name_score = entry_score(&by_name, &matcher).expect("the name matches");
    assert_eq!(name_score, matcher.score(&["cancer"]).expect("a match"));
    assert_eq!(entry_score(&by_tag, &matcher), Some(name_score - 1));
}

#[test]
fn a_shortcode_match_scores_above_the_same_match_in_the_words() {
    let matcher = ui::Matcher::new("crab");
    let by_code = emoji_with(&["crab"], "x", &[]);
    let by_name = emoji_with(&["x"], "crab", &[]);
    let name_score = entry_score(&by_name, &matcher).expect("the name matches");
    assert_eq!(
        entry_score(&by_code, &matcher),
        Some(name_score + SHORTCODE_SCORE_BONUS)
    );
}

#[test]
fn shortcodes_are_matched_each_on_its_own_never_joined() {
    // `grin face` is in no single shortcode; the words of the entry give
    // the match, without the shortcode bonus.
    let entry = emoji_with(&["grinning", "face"], "smiley", &[]);
    assert_eq!(entry_score(&entry, &ui::Matcher::new("grin face")), None);
    let entry = emoji_with(&["grinning", "face"], "grinning", &["face"]);
    assert_eq!(
        entry_score(&entry, &ui::Matcher::new("grin face")),
        ui::Matcher::new("grin face").score(&["grinning face"])
    );
}

#[test]
fn an_entry_without_a_shortcode_is_never_found() {
    let entry = emoji_with(&[], "crab", &[]);
    assert_eq!(entry_score(&entry, &ui::Matcher::new("crab")), None);
    assert_eq!(entry_score(&entry, &ui::Matcher::new("")), None);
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

// ----- the cells of an excerpt -----------------------------

/// The cells of the picker's grid as the view hands them over.
fn grid_cells(tree: &mut ui::Primitive<PickerMsg>) -> &mut ui::RowSource<ui::Primitive<PickerMsg>> {
    match tree {
        ui::Primitive::VirtualGrid(grid) => &mut grid.cells,
        ui::Primitive::Div(div) => div
            .children
            .iter_mut()
            .find(|child| matches!(child, ui::Primitive::VirtualGrid(_) | ui::Primitive::Div(_)))
            .map(grid_cells)
            .expect("the view holds the grid"),
        other => panic!("a column around the grid, got {other:?}"),
    }
}

/// The picker on the empty query, built outside a session.
fn unfiltered_picker() -> PickerView {
    let catalogue = Arc::new(Catalogue::new(parse_emoji_data()));
    let matcher = Arc::new(ui::Matcher::new(""));
    PickerView {
        matches: find(&catalogue, &matcher).into(),
        catalogue,
        matcher,
        selected: None,
    }
}

/// Before the host has asked for any window, the first excerpt takes the
/// cells the node budget holds, and the picker builds those and the one
/// that overflows the budget.
#[test]
fn the_first_excerpt_of_the_picker_fills_the_node_budget() {
    use std::ops::Range;
    use std::sync::{Arc, Mutex};
    use torchsnap_gadget_ui::excerpt::{self, Asks};

    let picker = unfiltered_picker();
    let mut tree = picker.view();
    let cells = grid_cells(&mut tree);
    let asked: Arc<Mutex<Vec<Range<usize>>>> = Arc::default();
    let log = Arc::clone(&asked);
    let inner = std::mem::take(cells);
    let cell_nodes = inner.clone().into_range(0..1)[0].node_count();
    *cells = ui::RowSource::new(inner.len(), move |range: Range<usize>| {
        log.lock()
            .expect("no test panics holding it")
            .push(range.clone());
        inner.clone().into_range(range)
    });

    let cut = excerpt::cut(&mut tree, &Asks::default(), excerpt::MAX_EXCERPT_NODES);
    let expected =
        (excerpt::MAX_EXCERPT_NODES as usize / cell_nodes).min(excerpt::MAX_EXCERPT_ITEMS as usize);
    let grid = &cut.collections[0];
    assert_eq!((grid.offset, grid.sent as usize), (0, expected));
    let built: usize = asked
        .lock()
        .expect("no test panics holding it")
        .iter()
        .map(ExactSizeIterator::len)
        .sum();
    assert_eq!(built, expected + 1);
}

#[test]
fn the_picker_builds_cells_only_for_the_excerpt_the_sdk_sends() {
    use std::ops::Range;
    use std::sync::{Arc, Mutex};
    use torchsnap_gadget_ui::excerpt::{self, Asks, ExcerptAsk};

    let picker = unfiltered_picker();
    assert!(
        picker.matches.len() > 1_000,
        "{} cells",
        picker.matches.len()
    );
    let mut tree = picker.view();

    let cells = grid_cells(&mut tree);
    assert!(cells.is_source(), "the view builds no cell itself");
    assert_eq!(cells.len(), picker.matches.len());
    // The grid's source again, counting the ranges the cut asks it for.
    let asked: Arc<Mutex<Vec<Range<usize>>>> = Arc::default();
    let log = Arc::clone(&asked);
    let inner = std::mem::take(cells);
    *cells = ui::RowSource::new(inner.len(), move |range: Range<usize>| {
        log.lock()
            .expect("no test panics holding it")
            .push(range.clone());
        inner.clone().into_range(range)
    });

    let asks = Asks {
        excerpts: vec![ExcerptAsk {
            start: 900,
            count: 5,
            ..ExcerptAsk::default_for("emoji")
        }],
        ..Asks::default()
    };
    let cut = excerpt::cut(&mut tree, &asks, excerpt::MAX_EXCERPT_NODES);
    let built: usize = asked
        .lock()
        .expect("no test panics holding it")
        .iter()
        .map(ExactSizeIterator::len)
        .sum();
    assert_eq!(built, 5, "the cells the excerpt sends, no others");
    let grid = &cut.collections[0];
    assert_eq!((grid.offset, grid.sent), (900, 5));
    let sent: Vec<String> = grid_cells(&mut tree)
        .built()
        .iter()
        .filter_map(|cell| ui::path::key_of(cell).map(str::to_owned))
        .collect();
    let expected: Vec<String> = picker.matches[900..905]
        .iter()
        .map(|&index| picker.catalogue.entries[index].emoji.clone())
        .collect();
    assert_eq!(sent, expected);
}
