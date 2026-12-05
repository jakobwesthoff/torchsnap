// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the window that count how often the key cleaner and the
//! matcher run. The counters exist in this crate's test build only.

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

#[test]
fn a_list_of_ascii_keys_is_scanned_without_the_cleaner() {
    let keys = keys(10_000);
    let before = window::cleaned_keys();
    let request = WindowRequest {
        selected: Some("k9999".into()),
        ..ask(0, 50)
    };
    let collection = under(request, list(&keys, 0));
    assert_eq!(collection.selected_index, Some(9_999));
    assert_eq!(window::cleaned_keys(), before);
}

fn animals() -> Vec<(String, String)> {
    (0..2_000)
        .map(|n| (format!("a{n}"), format!("Animal {n}")))
        .collect()
}

fn row(entry: &(String, String)) -> ui::Item<Msg> {
    ui::item(entry.0.as_str(), entry.1.as_str()).primary("Pick", "pick")
}

fn counted(entries: &[(String, String)]) -> ui::Collection<'_, Msg> {
    ui::list("Animals")
        .filter_matcher()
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
    let _ = under_memo(moved("animal", 0), &mut memo, counted(&entries));
    let runs = crate::filter::matcher_runs();
    // A tick reached the view, so the memo checks the texts.
    let _ = under_memo(moved("animal", 50), &mut memo, counted(&entries));
    assert_eq!(
        crate::filter::matcher_runs(),
        runs,
        "the same texts reuse the result"
    );
}
