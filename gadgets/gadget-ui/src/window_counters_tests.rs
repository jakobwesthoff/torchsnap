// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the window that count how often the key cleaner and the
//! matcher run. Both are passed in: the scan takes the cleaner as a
//! parameter and the collection takes the matcher through
//! `filter_matcher_with`.

use std::cell::Cell;
use std::ops::Range;

use crate::filter::{Filtered, MatchText, filter_items};
use crate::model::{CollectionNode, Kind};
use crate::ui::{self, Accessory};
use crate::window::{self, WindowRequest};

type Msg = &'static str;

fn keys(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("k{n}")).collect()
}

fn item(key: &str, extra: usize) -> ui::Item<Msg> {
    (0..extra).fold(ui::item(key, "Title"), |item, n| {
        item.accessory(Accessory::text(format!("a{n}")))
    })
}

fn list(keys: &[String], extra: usize) -> ui::Collection<'_, Msg> {
    ui::list("Many").items(keys, |key| key.as_str(), move |key| item(key, extra))
}

fn collection_of(node: ui::Node<Msg>) -> CollectionNode<Msg> {
    match node.kind() {
        Kind::Collection(collection) => collection.clone(),
        other => panic!("not a collection: {other:?}"),
    }
}

/// The collection as it turns into a node under `request`.
fn under(request: WindowRequest, list: ui::Collection<'_, Msg>) -> CollectionNode<Msg> {
    let node: ui::Node<Msg> = window::scope(request, || list.into());
    collection_of(node)
}

fn ask(start: u32, count: u32) -> WindowRequest {
    WindowRequest {
        start,
        count,
        ..WindowRequest::default()
    }
}

/// The index `find_key_with` finds for `wanted` among `keys`, and how many
/// keys reached the cleaner on the way.
fn scan(keys: &[String], wanted: &str) -> (Option<u32>, u64) {
    let cleaned = Cell::new(0u64);
    let found = window::find_key_with(
        wanted,
        u32::try_from(keys.len()).expect("a test list is short"),
        |index| std::borrow::Cow::Borrowed(keys[index as usize].as_str()),
        |raw| {
            cleaned.set(cleaned.get() + 1);
            torchsnap_ui_kit::text::clean_text(raw)
        },
    );
    (found, cleaned.get())
}

#[test]
fn a_list_of_ascii_keys_is_scanned_without_the_cleaner() {
    let keys = keys(10_000);

    assert_eq!(scan(&keys, "k9999"), (Some(9_999), 0));
}

#[test]
fn only_the_keys_that_are_not_printable_ascii_reach_the_cleaner() {
    let keys: Vec<String> = ["a", "caf\u{e9}", "b", "caf\u{e9}2", "c"]
        .map(str::to_owned)
        .into();

    // The wanted key once, then the two keys the scan visits that are not
    // ASCII: the one before the match and the match itself.
    assert_eq!(scan(&keys, "caf\u{e9}2"), (Some(3), 3));
}

#[test]
fn a_selected_key_of_an_ascii_list_is_found_through_the_window() {
    let keys = keys(10_000);
    let request = WindowRequest {
        selected: Some("k9999".into()),
        ..ask(0, 50)
    };

    let collection = under(request, list(&keys, 0));

    assert_eq!(collection.selected_index, Some(9_999));
}

fn animals() -> Vec<(String, String)> {
    (0..2_000)
        .map(|n| (format!("a{n}"), format!("Animal {n}")))
        .collect()
}

fn row(entry: &(String, String)) -> ui::Item<Msg> {
    ui::item(entry.0.as_str(), entry.1.as_str()).primary("Pick", "pick")
}

thread_local! {
    static MATCHER_RUNS: Cell<u64> = const { Cell::new(0) };
}

/// The host's matcher, counting its runs on this thread.
fn counting_matcher(sections: &[Range<usize>], items: &[MatchText], query: &str) -> Filtered {
    MATCHER_RUNS.set(MATCHER_RUNS.get() + 1);
    filter_items(sections, items, query)
}

fn counted(entries: &[(String, String)]) -> ui::Collection<'_, Msg> {
    ui::list("Animals")
        .filter_matcher_with(counting_matcher)
        .items(entries, |entry| entry.0.as_str(), row)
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
    collection_of(node)
}

#[test]
fn an_unchanged_list_is_not_matched_again_after_an_update() {
    let entries = animals();
    let mut memo = window::FilterMemo::default();
    let before = MATCHER_RUNS.get();
    let _ = under_memo(moved("animal", 0), &mut memo, counted(&entries));
    let runs = MATCHER_RUNS.get();
    assert_eq!(runs, before + 1, "the first window runs the matcher once");
    // A tick reached the view, so the memo checks the texts.
    let _ = under_memo(moved("animal", 50), &mut memo, counted(&entries));
    assert_eq!(MATCHER_RUNS.get(), runs, "the same texts reuse the result");
}
