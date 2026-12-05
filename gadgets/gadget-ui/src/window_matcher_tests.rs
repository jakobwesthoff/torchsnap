// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the matcher a collection runs before it windows: a list too
//! long to send whole is filtered by the query where it is built, so the
//! window holds matches only.

use crate::model;
use std::cell::Cell;

use crate::model::{Caps, DiagnosticKind, ValidCollection};
use crate::node::CollectionNode;
use crate::ui;
use crate::window::{self, WindowRequest};
use crate::{Icon, Value};

type Msg = String;

/// 2 000 animals; every 100th is a crab, the others are plain numbers.
fn animals() -> Vec<(String, String)> {
    (0..2_000)
        .map(|n| {
            let title = if n % 100 == 7 {
                format!("Crab {n}")
            } else {
                format!("Animal {n}")
            };
            (format!("a{n}"), title)
        })
        .collect()
}

fn row(entry: &(String, String)) -> ui::Item<Msg> {
    ui::item(entry.0.as_str(), entry.1.as_str()).primary("Pick", entry.0.clone())
}

fn query(text: &str) -> WindowRequest {
    WindowRequest {
        query: text.to_owned(),
        query_changed: true,
        ..WindowRequest::default()
    }
}

fn node_of(request: WindowRequest, list: ui::Collection<'_, Msg>) -> ui::Node<Msg> {
    window::scope(request, || list.into())
}

fn collection_of(node: &ui::Node<Msg>) -> &CollectionNode<Msg> {
    match node.kind() {
        model::Kind::Collection(collection) => collection,
        other => panic!("not a collection: {other:?}"),
    }
}

fn titles(collection: &CollectionNode<Msg>) -> Vec<&str> {
    collection
        .items
        .iter()
        .map(|item| item.title_text())
        .collect()
}

fn valid(node: &ui::Node<Msg>) -> model::Checked<model::ValidView<Icon>> {
    let wire = node
        .encode_with(|message| Ok(message.clone()))
        .expect("encodes");
    model::validate_view(&wire, &Caps::HOST).unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn collection(view: &model::ValidView<Icon>) -> &ValidCollection<Icon> {
    view.collection().expect("a collection")
}

#[test]
fn a_long_matcher_list_sends_only_matches_best_first() {
    let animals = animals();
    let list = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row);
    let node = node_of(query("crab"), list);
    let built = collection_of(&node);

    assert_eq!(built.total, 20, "one crab in every hundred");
    assert_eq!(
        built.items.len(),
        20,
        "a filtered list this short goes whole"
    );
    assert!(titles(built).iter().all(|title| title.starts_with("Crab")));
    assert!(built.matcher_applied);
    assert!(!built.no_matches);
    assert_eq!(built.items[0].title_highlight_offsets(), [0, 1, 2, 3]);

    let checked = valid(&node);
    let collection = collection(&checked.value);
    assert!(collection.matcher_applied());
    assert_eq!(collection.total(), 20);
    let first = collection.items()[0].item().expect("an item");
    assert_eq!(
        first.title_highlights(),
        [0, 1, 2, 3],
        "the host keeps them"
    );
    assert!(
        collection.filter_by("crab").is_none(),
        "the host does not filter again"
    );
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

#[test]
fn a_filtered_list_too_long_to_send_whole_is_windowed_over_the_matches() {
    let animals = animals();
    let list = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row);
    let request = WindowRequest {
        start: 100,
        count: 50,
        query: "animal".into(),
        ..WindowRequest::default()
    };
    let node = node_of(request, list);
    let built = collection_of(&node);
    assert_eq!(built.total, 1_980);
    assert_eq!(built.offset, 100);
    assert_eq!(built.items.len(), 50);
    assert!(
        titles(built)
            .iter()
            .all(|title| title.starts_with("Animal"))
    );
}

#[test]
fn the_matcher_orders_matches_inside_each_section_and_drops_empty_ones() {
    let fish = [("f1", "Trout"), ("f2", "Big crab"), ("f3", "Crab")];
    let birds = [("b1", "Sparrow")];
    let mut list = ui::list::<Msg>("Food").filter_matcher();
    for (title, entries) in [("Fish", &fish[..]), ("Birds", &birds[..])] {
        list = list.section(
            title,
            entries,
            |entry| entry.0,
            |entry| ui::item(entry.0, entry.1),
        );
    }
    // Pad the list past the inline budget, so the gadget's side filters.
    let padding: Vec<String> = (0..400).map(|n| format!("p{n}")).collect();
    let list = list.section(
        "Padding",
        &padding,
        |key| key.as_str(),
        |key| ui::item(key.as_str(), "Filler"),
    );

    let node = node_of(query("crab"), list);
    let built = collection_of(&node);
    assert_eq!(
        titles(built),
        ["Crab", "Big crab"],
        "a match at the start ranks first"
    );
    let table: Vec<(&str, usize)> = built
        .sections
        .iter()
        .map(|section| (section.title.as_str(), section.first))
        .collect();
    assert_eq!(table, [("Fish", 0)], "Birds and Padding hold no match");
}

#[test]
fn a_query_that_matches_nothing_says_so() {
    let animals = animals();
    let list = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row);
    let node = node_of(query("zebra"), list);
    let built = collection_of(&node);
    assert_eq!(built.total, 0);
    assert!(built.no_matches);
    assert!(collection(&valid(&node).value).no_matches());

    let empty = node_of(query("zebra"), ui::list::<Msg>("Animals").filter_matcher());
    assert!(
        !collection_of(&empty).no_matches,
        "an empty list is empty, not unmatched"
    );
}

#[test]
fn a_list_short_enough_to_send_whole_is_left_to_the_host() {
    let animals = animals();
    let list =
        ui::list("Animals")
            .filter_matcher()
            .items(&animals[..100], |entry| entry.0.as_str(), row);
    let node = node_of(query("crab"), list);
    let built = collection_of(&node);
    assert_eq!(built.total, 100);
    assert!(!built.matcher_applied);
    let checked = valid(&node);
    let filtered = collection(&checked.value)
        .filter_by("crab")
        .expect("the host filters a whole list");
    assert_eq!(filtered.sections[0].items[0].index, 7);
}

#[test]
fn a_blank_query_or_a_list_without_the_matcher_is_not_filtered() {
    let animals = animals();
    let blank = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row);
    let built = node_of(query("  "), blank);
    assert_eq!(collection_of(&built).total, 2_000);
    assert!(!collection_of(&built).matcher_applied);

    let gadget = ui::list("Animals").items(&animals, |entry| entry.0.as_str(), row);
    let built = node_of(query("crab"), gadget);
    assert_eq!(collection_of(&built).total, 2_000);
}

#[test]
fn the_gadget_s_own_highlights_give_way_to_the_matcher_s() {
    let entries: Vec<String> = (0..400).map(|n| format!("Crab {n}")).collect();
    let list = ui::list::<Msg>("Crabs").filter_matcher().items(
        &entries,
        |title| title.as_str(),
        |title| ui::item(title.as_str(), title.as_str()).title_highlights(vec![5, 6]),
    );
    let node = node_of(query("crab"), list);
    let built = collection_of(&node);
    assert_eq!(built.items[0].title_highlight_offsets(), [0, 1, 2, 3]);
}

#[test]
fn highlights_point_into_the_cleaned_title_in_utf16_units() {
    let entries = [("z", "\u{200B}crab"), ("s", "\u{1F980} crab")];
    let padding: Vec<String> = (0..400).map(|n| format!("p{n}")).collect();
    let list = ui::list::<Msg>("Crabs")
        .filter_matcher()
        .items(
            &entries,
            |entry| entry.0,
            |entry| ui::item(entry.0, entry.1),
        )
        .items(
            &padding,
            |key| key.as_str(),
            |key| ui::item(key.as_str(), "Filler"),
        );
    let node = node_of(query("crab"), list);
    let checked = valid(&node);
    let sent = collection(&checked.value);
    let highlights = |key: &str| {
        sent.items()
            .iter()
            .filter_map(|slot| slot.item())
            .find(|item| item.key() == key)
            .expect("a match")
            .title_highlights()
            .to_vec()
    };
    assert_eq!(
        highlights("z"),
        [0, 1, 2, 3],
        "the zero-width space is gone"
    );
    assert_eq!(
        highlights("s"),
        [3, 4, 5, 6],
        "the crab emoji takes two units"
    );

    // The host's matcher marks the same letters of the same text.
    let whole = ui::list::<Msg>("Crabs").filter_matcher().items(
        &entries[..1],
        |entry| entry.0,
        |entry| ui::item(entry.0, entry.1),
    );
    let whole = valid(&whole.into());
    let host = collection(&whole.value).filter_by("crab").expect("whole");
    assert_eq!(host.sections[0].items[0].title_highlights, [0, 1, 2, 3]);
}

#[test]
fn the_window_s_indices_count_over_the_matches() {
    let animals = animals();
    let list = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row)
        .initial("a207");
    let request = WindowRequest {
        select: Some("a1907".into()),
        ..query("crab")
    };
    let built = node_of(request, list);
    let built = collection_of(&built);
    assert_eq!(built.select_index, Some(19));
    assert_eq!(built.initial_index, Some(2));
}

#[test]
fn messages_are_encoded_for_the_window_only() {
    let animals = animals();
    let list = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row);
    let request = WindowRequest {
        count: 30,
        query: "animal".into(),
        ..WindowRequest::default()
    };
    let node = node_of(request, list);
    let encoded = Cell::new(0);
    node.encode_with(|message| {
        encoded.set(encoded.get() + 1);
        Ok(message.clone())
    })
    .expect("encodes");
    assert_eq!(encoded.get(), 30);
}

#[test]
fn the_validator_drops_highlights_on_a_matcher_list_it_filters_itself() {
    let row = ui::item::<Msg>("a", "Apple").title_highlights(vec![0]);
    let checked = valid(&ui::list("Fruit").filter_matcher().item(row).into());
    assert!(
        collection(&checked.value).items()[0]
            .item()
            .expect("an item")
            .title_highlights()
            .is_empty()
    );
    let kinds: Vec<_> = checked.diagnostics.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::HighlightsDropped]);
}

#[test]
fn matcher_applied_and_no_matches_are_flags_on_the_wire() {
    let animals = animals();
    let list = ui::list("Animals")
        .filter_matcher()
        .items(&animals, |entry| entry.0.as_str(), row);
    let wire = node_of(query("zebra"), list)
        .encode_with(|message| Ok(message.clone()))
        .expect("encodes");
    let flag = |name: &str| {
        wire.nodes[0]
            .props
            .iter()
            .find(|prop| prop.name == name)
            .map(|prop| prop.value.clone())
    };
    assert_eq!(flag("matcher-applied"), Some(Value::Flag(true)));
    assert_eq!(flag("no-matches"), Some(Value::Flag(true)));
}

// --- the filter result a session keeps ------------------------------------------

/// The list of `animals` with a counter of the items built.
fn counted<'a>(entries: &'a [(String, String)], built: &'a Cell<usize>) -> ui::Collection<'a, Msg> {
    ui::list("Animals").filter_matcher().items(
        entries,
        |entry| entry.0.as_str(),
        move |entry| {
            built.set(built.get() + 1);
            row(entry)
        },
    )
}

fn moved(text: &str, start: u32) -> WindowRequest {
    WindowRequest {
        query: text.to_owned(),
        start,
        count: 50,
        ..WindowRequest::default()
    }
}

fn under_memo(
    request: WindowRequest,
    memo: &mut window::FilterMemo,
    list: ui::Collection<'_, Msg>,
) -> CollectionNode<Msg> {
    let node: ui::Node<Msg> = window::scope_with_memo(request, memo, || list.into());
    collection_of(&node).clone()
}

#[test]
fn a_window_move_under_the_same_query_builds_only_the_window() {
    let entries = animals();
    let built = Cell::new(0);
    let mut memo = window::FilterMemo::default();

    let first = under_memo(query("animal"), &mut memo, counted(&entries, &built));
    assert_eq!(built.get(), 2_000, "the first call matches every item");
    let total = first.total;

    built.set(0);
    // A pure window move: no event reached the view.
    memo.set_view_unchanged(true);
    let second = under_memo(moved("animal", 100), &mut memo, counted(&entries, &built));
    assert!(
        built.get() <= 50,
        "only the window is built: {}",
        built.get()
    );
    assert_eq!(second.total, total);
    assert_eq!(second.offset, 100);
    assert!(second.matcher_applied);

    // The same window without the memo holds the same items.
    let fresh = collection_of(&node_of(
        moved("animal", 100),
        counted(&entries, &Cell::new(0)),
    ))
    .clone();
    assert_eq!(titles(&second), titles(&fresh));
    let highlights = |c: &CollectionNode<Msg>| {
        c.items
            .iter()
            .map(|item| item.title_highlight_offsets().to_vec())
            .collect::<Vec<_>>()
    };
    assert_eq!(highlights(&second), highlights(&fresh));
}

#[test]
fn a_new_query_or_a_changed_list_runs_the_matcher_again() {
    let entries = animals();
    let built = Cell::new(0);
    let mut memo = window::FilterMemo::default();
    let _ = under_memo(query("animal"), &mut memo, counted(&entries, &built));

    built.set(0);
    let crabs = under_memo(moved("crab", 0), &mut memo, counted(&entries, &built));
    assert_eq!(built.get(), 2_000, "a new query matches again");
    assert_eq!(crabs.total, 20);
    assert_eq!(crabs.items.len(), 20, "a few matches go whole");

    let mut changed = entries.clone();
    changed[7].0 = "renamed".into();
    built.set(0);
    let _ = under_memo(moved("crab", 0), &mut memo, counted(&changed, &built));
    assert_eq!(built.get(), 2_000, "a list with other keys matches again");
}

#[test]
fn a_changed_title_under_the_same_keys_and_query_is_matched_again() {
    let mut entries = animals();
    let mut memo = window::FilterMemo::default();
    let before = under_memo(
        moved("crab", 0),
        &mut memo,
        counted(&entries, &Cell::new(0)),
    );
    assert_eq!(before.total, 20);

    // The gadget's update renamed an animal; its key stays.
    entries[8].1 = "Crab 8".into();
    let after = under_memo(
        moved("crab", 0),
        &mut memo,
        counted(&entries, &Cell::new(0)),
    );
    assert_eq!(after.total, 21, "the renamed animal matches");
    assert!(titles(&after).contains(&"Crab 8"));
}

#[test]
fn an_unchanged_list_is_not_matched_again_after_an_update() {
    let entries = animals();
    let mut memo = window::FilterMemo::default();
    let _ = under_memo(
        moved("animal", 0),
        &mut memo,
        counted(&entries, &Cell::new(0)),
    );
    let runs = crate::filter::matcher_runs();
    // A tick reached the view, so the memo checks the texts.
    let _ = under_memo(
        moved("animal", 50),
        &mut memo,
        counted(&entries, &Cell::new(0)),
    );
    assert_eq!(
        crate::filter::matcher_runs(),
        runs,
        "the same texts reuse the result"
    );
}

/// Build and match 10 000 items once, for architecture 6.9. Run with
/// `cargo test --release -p torchsnap-gadget-ui -- --ignored --nocapture
/// build_and_match`.
#[test]
#[ignore = "a measurement, not a check"]
fn build_and_match_ten_thousand_items() {
    let entries: Vec<(String, String)> = (0..10_000)
        .map(|n| (format!("a{n}"), format!("Animal {n} of the zoo")))
        .collect();
    let started = std::time::Instant::now();
    let node = node_of(query("zoo 7"), counted(&entries, &Cell::new(0)));
    let elapsed = started.elapsed();
    println!(
        "build and match of 10 000 items: {elapsed:?}, {} matches",
        collection_of(&node).total
    );
}

/// The parts of a matcher call over 10 000 items, for the choice of how a
/// memo tells a changed list: building the items alone, building them and
/// hashing the text the matcher reads, and the whole call. Run like
/// `build_and_match_ten_thousand_items`.
#[test]
#[ignore = "a measurement, not a check"]
fn the_parts_of_a_matcher_call_over_ten_thousand_items() {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let entries: Vec<(String, String)> = (0..10_000)
        .map(|n| (format!("a{n}"), format!("Animal {n} of the zoo")))
        .collect();
    for round in 0..3 {
        let started = std::time::Instant::now();
        let first: Vec<ui::Item<Msg>> = entries.iter().map(row).collect();
        let built = started.elapsed();
        drop(first);

        let started = std::time::Instant::now();
        let items: Vec<ui::Item<Msg>> = entries.iter().map(row).collect::<Vec<_>>();
        let mut hasher = DefaultHasher::new();
        for item in &items {
            let text = crate::filter::MatchText::of(item);
            text.title.hash(&mut hasher);
            text.subtitle.hash(&mut hasher);
        }
        let hashed = started.elapsed();

        let started = std::time::Instant::now();
        let items: Vec<ui::Item<Msg>> = entries.iter().map(row).collect::<Vec<_>>();
        let mut raw = DefaultHasher::new();
        for item in &items {
            item.title_text().hash(&mut raw);
            item.subtitle_text().hash(&mut raw);
            item.keyword_list().hash(&mut raw);
        }
        let raw_hashed = started.elapsed();
        println!(
            "round {round}: build and hash the raw texts {raw_hashed:?} ({})",
            raw.finish() % 10
        );

        let started = std::time::Instant::now();
        let node = node_of(query("zoo 7"), counted(&entries, &Cell::new(0)));
        let matched = started.elapsed();
        println!(
            "round {round}: build {built:?}, build and hash the texts {hashed:?}, build and match {matched:?} ({} matches, {} hash)",
            collection_of(&node).total,
            hasher.finish() % 10
        );
        drop(items);
    }
}
