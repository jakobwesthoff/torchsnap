// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::search::Unresolved;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::{ScoredEntry, SourcedEntry};
use torchsnap_ui_kit::{Actions, Slot};

fn store_with_entry(actions: Actions<String>) -> EntryStore {
    let mut store = EntryStore::default();
    let mut row = entry("e1", 1);
    row.actions = actions;
    insert(&mut store, "gadget-a", &[row]);
    store
}

/// The rows of an answer of `gadget`, as the store takes them.
fn rows(gadget: &str, entries: &[ScoredEntry]) -> (ResultSource, Arc<Hits>) {
    let rows = entries
        .iter()
        .map(|entry| SourcedEntry::new(gid(gadget), entry.clone()))
        .collect();
    (
        ResultSource::Gadget { id: gid(gadget) },
        Arc::new(Hits::answered(rows)),
    )
}

fn insert(store: &mut EntryStore, gadget: &str, entries: &[ScoredEntry]) {
    let (source, hits) = rows(gadget, entries);
    store.insert(source, hits);
}

/// A row whose primary action runs `command`.
fn worded(id: &str, command: &str) -> ScoredEntry {
    ScoredEntry {
        actions: Actions::new().primary("Open", command.to_owned()),
        ..entry(id, 1)
    }
}

/// The command of the primary action of the row, if the store holds it.
fn run(store: &EntryStore, gadget: &str, id: &str) -> Option<String> {
    store.command(&address(gadget, id), Slot::Primary).ok()
}

fn entry(id: &str, score: u32) -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_string(),
        subtitle: None,
        icon: None,
        score,
        title_positions: Utf16Positions::empty(),
        subtitle_positions: Utf16Positions::empty(),
        actions: Actions::new().primary("Open", id.to_owned()),
    }
}

#[test]
fn the_command_of_a_stored_row_is_found_by_its_address() {
    let mut store = EntryStore::default();
    insert(&mut store, "gadget-a", &[entry("e1", 100), entry("e2", 50)]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("e1"));
    assert_eq!(run(&store, "gadget-a", "e2").as_deref(), Some("e2"));
}

#[test]
fn a_row_that_was_not_sent_is_unknown() {
    let mut store = EntryStore::default();
    insert(&mut store, "gadget-a", &[entry("e1", 100)]);
    assert!(run(&store, "gadget-a", "missing").is_none());
}

#[test]
fn a_row_of_another_gadget_is_unknown() {
    let mut store = EntryStore::default();
    insert(&mut store, "gadget-a", &[entry("e1", 100)]);
    assert!(run(&store, "other-gadget", "e1").is_none());
}

#[test]
fn same_id_different_sources_stored_independently() {
    let mut store = EntryStore::default();
    insert(&mut store, "gadget-a", &[worded("shared-id", "a")]);
    insert(&mut store, "gadget-b", &[worded("shared-id", "b")]);
    assert_eq!(run(&store, "gadget-a", "shared-id").as_deref(), Some("a"));
    assert_eq!(run(&store, "gadget-b", "shared-id").as_deref(), Some("b"));
}

#[test]
fn a_later_batch_of_a_source_replaces_the_earlier_one() {
    let mut store = EntryStore::default();
    insert(
        &mut store,
        "gadget-a",
        &[worded("e1", "before"), entry("gone", 1)],
    );
    insert(&mut store, "gadget-a", &[worded("e1", "after")]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("after"));
    assert!(run(&store, "gadget-a", "gone").is_none());
}

/// A gadget's answer and the catalogs can both hold one of its rows.
#[test]
fn a_row_of_two_sources_runs_as_in_the_batch_that_came_last() {
    let mut store = EntryStore::default();
    let (_, listed) = rows("gadget-a", &[worded("e1", "listed")]);
    insert(&mut store, "gadget-a", &[worded("e1", "answered")]);
    store.insert(ResultSource::Catalog, Arc::clone(&listed));
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("listed"));

    insert(&mut store, "gadget-a", &[worded("e1", "answered")]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("answered"));
}

#[test]
fn an_empty_slot_of_a_row_is_named_apart_from_an_unknown_row() {
    let mut store = EntryStore::default();
    insert(&mut store, "gadget-a", &[entry("e1", 1)]);

    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Secondary),
        Err(Unresolved::EmptySlot)
    );
    assert_eq!(
        store.command(&address("gadget-a", "e2"), Slot::Primary),
        Err(Unresolved::UnknownEntry)
    );
}

#[test]
fn action_commands_round_trip() {
    let mut store = EntryStore::default();
    let command = r#"{"OpenUrl":"https://example.com"}"#;
    insert(&mut store, "gadget-a", &[worded("e1", command)]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some(command));
}

#[test]
fn the_command_in_the_slot_of_a_row_is_found() {
    let store = store_with_entry(
        Actions::new()
            .primary("Join", "join".to_string())
            .copy("copy".to_string()),
    );
    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Copy),
        Ok("copy".to_string())
    );
    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Primary),
        Ok("join".to_string())
    );
}

#[test]
fn an_empty_slot_is_reported() {
    let store = store_with_entry(Actions::new().primary("Join", "join".to_string()));
    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Delete),
        Err(Unresolved::EmptySlot)
    );
}

#[test]
fn an_unknown_row_is_reported() {
    let store = store_with_entry(Actions::new().primary("Join", "join".to_string()));
    assert_eq!(
        store.command(&address("gadget-a", "missing"), Slot::Primary),
        Err(Unresolved::UnknownEntry)
    );
    assert_eq!(
        store.command(&address("gadget-b", "e1"), Slot::Primary),
        Err(Unresolved::UnknownEntry)
    );
}
