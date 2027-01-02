// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::search::Unresolved;
use crate::test_support::mock_gadget::store_with_entry;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::{ScoredEntry, SourcedEntry};
use torchsnap_ui_kit::{Actions, Slot};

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

fn insert(store: &EntryStore, generation: SearchGeneration, gadget: &str, entries: &[ScoredEntry]) {
    let (source, hits) = rows(gadget, entries);
    store.insert(generation, source, hits);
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
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(
        &store,
        generation,
        "gadget-a",
        &[entry("e1", 100), entry("e2", 50)],
    );
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("e1"));
    assert_eq!(run(&store, "gadget-a", "e2").as_deref(), Some("e2"));
}

#[test]
fn a_row_that_was_not_sent_is_unknown() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(&store, generation, "gadget-a", &[entry("e1", 100)]);
    assert!(run(&store, "gadget-a", "missing").is_none());
}

#[test]
fn a_row_of_another_gadget_is_unknown() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(&store, generation, "gadget-a", &[entry("e1", 100)]);
    assert!(run(&store, "other-gadget", "e1").is_none());
}

#[test]
fn begin_search_empties_the_store() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(&store, generation, "gadget-a", &[entry("e1", 100)]);
    store.begin_search();
    assert!(run(&store, "gadget-a", "e1").is_none());
}

#[test]
fn begin_search_returns_a_new_generation_each_time() {
    let store = EntryStore::new();
    let first = store.begin_search();
    let second = store.begin_search();
    assert_ne!(first, second);
}

#[test]
fn only_the_latest_generation_is_current() {
    let store = EntryStore::new();
    let first = store.begin_search();
    assert!(store.is_current(first));

    let second = store.begin_search();

    assert!(!store.is_current(first));
    assert!(store.is_current(second));
}

#[test]
fn insert_for_an_older_generation_is_dropped() {
    let store = EntryStore::new();
    let old = store.begin_search();
    store.begin_search();
    insert(&store, old, "gadget-a", &[entry("e1", 100)]);
    assert!(run(&store, "gadget-a", "e1").is_none());
}

// The interleaving of two overlapping searches: S1 starts, S2
// starts and clears, then a slow gadget's S1 results arrive
// after S2's. Only S2's entries may remain.
#[test]
fn overlapping_searches_keep_only_the_newer_results() {
    let store = EntryStore::new();
    let s1 = store.begin_search();
    insert(&store, s1, "catalog", &[entry("old-catalog", 10)]);
    let s2 = store.begin_search();
    insert(&store, s2, "gadget-a", &[worded("shared", "new")]);
    insert(
        &store,
        s1,
        "gadget-a",
        &[worded("shared", "old"), entry("old-only", 5)],
    );

    assert_eq!(
        run(&store, "gadget-a", "shared").as_deref(),
        Some("new"),
        "s1 must not overwrite s2's row"
    );
    assert!(run(&store, "gadget-a", "old-only").is_none());
    assert!(run(&store, "catalog", "old-catalog").is_none());
}

#[test]
fn same_id_different_sources_stored_independently() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(&store, generation, "gadget-a", &[worded("shared-id", "a")]);
    insert(&store, generation, "gadget-b", &[worded("shared-id", "b")]);
    assert_eq!(run(&store, "gadget-a", "shared-id").as_deref(), Some("a"));
    assert_eq!(run(&store, "gadget-b", "shared-id").as_deref(), Some("b"));
}

#[test]
fn a_later_batch_of_a_source_replaces_the_earlier_one() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(
        &store,
        generation,
        "gadget-a",
        &[worded("e1", "before"), entry("gone", 1)],
    );
    insert(&store, generation, "gadget-a", &[worded("e1", "after")]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("after"));
    assert!(run(&store, "gadget-a", "gone").is_none());
}

/// A gadget's answer and the catalogs can both hold one of its rows.
#[test]
fn a_row_of_two_sources_runs_as_in_the_batch_that_came_last() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    let (_, listed) = rows("gadget-a", &[worded("e1", "listed")]);
    insert(&store, generation, "gadget-a", &[worded("e1", "answered")]);
    store.insert(generation, ResultSource::Catalog, Arc::clone(&listed));
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("listed"));

    insert(&store, generation, "gadget-a", &[worded("e1", "answered")]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some("answered"));
}

#[test]
fn an_empty_slot_of_a_row_is_named_apart_from_an_unknown_row() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(&store, generation, "gadget-a", &[entry("e1", 1)]);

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
    let store = EntryStore::new();
    let generation = store.begin_search();
    let command = r#"{"OpenUrl":"https://example.com"}"#;
    insert(&store, generation, "gadget-a", &[worded("e1", command)]);
    assert_eq!(run(&store, "gadget-a", "e1").as_deref(), Some(command));
}

// ---- the inline view's slot ----------------------------

fn commands(primary: &str) -> Actions<String> {
    Actions::new().primary("Do", primary.to_owned())
}

#[test]
fn the_command_of_a_filled_inline_slot_is_found_by_owner_key_and_serial() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert_inline(generation, &gid("calc"), "answer", 7, commands("copy"));
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Primary),
        Ok("copy".to_owned())
    );
}

#[test]
fn an_empty_slot_is_named_apart_from_a_stale_inline() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert_inline(generation, &gid("calc"), "answer", 7, commands("copy"));
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Secondary),
        Err(InlineUnresolved::EmptySlot)
    );
}

#[test]
fn another_serial_key_or_owner_finds_nothing() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert_inline(generation, &gid("calc"), "answer", 7, commands("copy"));
    for (owner, key, serial) in [
        ("calc", "answer", 6),
        ("calc", "other", 7),
        ("other", "answer", 7),
    ] {
        assert_eq!(
            store.inline_command(&gid(owner), key, serial, Slot::Primary),
            Err(InlineUnresolved::Stale),
            "{owner} {key} {serial}"
        );
    }
}

#[test]
fn a_newer_winner_replaces_the_slot() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert_inline(generation, &gid("calc"), "answer", 7, commands("old"));
    store.insert_inline(generation, &gid("other"), "x", 8, commands("new"));
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Primary),
        Err(InlineUnresolved::Stale)
    );
    assert_eq!(
        store.inline_command(&gid("other"), "x", 8, Slot::Primary),
        Ok("new".to_owned())
    );
}

#[test]
fn a_new_search_and_an_old_generation_drop_the_inline() {
    let store = EntryStore::new();
    let old = store.begin_search();
    store.insert_inline(old, &gid("calc"), "answer", 7, commands("copy"));
    let current = store.begin_search();
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Primary),
        Err(InlineUnresolved::Stale)
    );
    store.insert_inline(old, &gid("calc"), "answer", 8, commands("late"));
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 8, Slot::Primary),
        Err(InlineUnresolved::Stale),
        "the older search's inline arrived too late"
    );
    store.insert_inline(current, &gid("calc"), "answer", 9, commands("now"));
    assert!(
        store
            .inline_command(&gid("calc"), "answer", 9, Slot::Primary)
            .is_ok()
    );
}

#[test]
fn clearing_the_inline_forgets_it_only_for_its_own_search() {
    let store = EntryStore::new();
    let old = store.begin_search();
    let current = store.begin_search();
    store.insert_inline(current, &gid("calc"), "answer", 7, commands("copy"));

    store.clear_inline(old);
    assert!(
        store
            .inline_command(&gid("calc"), "answer", 7, Slot::Primary)
            .is_ok(),
        "an older search's clear arrives too late"
    );

    store.clear_inline(current);
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Primary),
        Err(InlineUnresolved::Stale)
    );
}

#[test]
fn a_row_with_the_inlines_key_is_a_different_entry() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    insert(
        &store,
        generation,
        "calc",
        &[worded("answer", "row-command")],
    );
    store.insert_inline(
        generation,
        &gid("calc"),
        "answer",
        7,
        commands("inline-command"),
    );

    assert_eq!(
        run(&store, "calc", "answer").as_deref(),
        Some("row-command")
    );
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Primary),
        Ok("inline-command".to_owned())
    );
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
