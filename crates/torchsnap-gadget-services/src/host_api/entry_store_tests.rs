// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::commands::types::EntryActions;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_ui_kit::Slot;

fn entry(id: &str, score: u32) -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_string(),
        subtitle: None,
        icon: None,
        score,
        title_positions: Utf16Positions::empty(),
        subtitle_positions: Utf16Positions::empty(),
        actions: EntryActions::new(),
    }
}

#[test]
fn insert_and_get_round_trip() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert(
        generation,
        &gid("gadget-a"),
        &[entry("e1", 100), entry("e2", 50)],
    );
    let e1 = store.get(&address("gadget-a", "e1")).expect("e1 present");
    assert_eq!(e1.id, ItemId::new("e1"));
    assert_eq!(e1.score, 100);
    let e2 = store.get(&address("gadget-a", "e2")).expect("e2 present");
    assert_eq!(e2.id, ItemId::new("e2"));
    assert_eq!(e2.score, 50);
}

#[test]
fn get_returns_none_for_missing_entry() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert(generation, &gid("gadget-a"), &[entry("e1", 100)]);
    assert!(store.get(&address("gadget-a", "missing")).is_none());
}

#[test]
fn get_returns_none_for_missing_source() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert(generation, &gid("gadget-a"), &[entry("e1", 100)]);
    assert!(store.get(&address("other-gadget", "e1")).is_none());
}

#[test]
fn begin_search_empties_the_store() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert(generation, &gid("gadget-a"), &[entry("e1", 100)]);
    store.begin_search();
    assert!(store.get(&address("gadget-a", "e1")).is_none());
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
    store.insert(old, &gid("gadget-a"), &[entry("e1", 100)]);
    assert!(store.get(&address("gadget-a", "e1")).is_none());
}

// The interleaving of two overlapping searches: S1 starts, S2
// starts and clears, then a slow gadget's S1 results arrive
// after S2's. Only S2's entries may remain.
#[test]
fn overlapping_searches_keep_only_the_newer_results() {
    let store = EntryStore::new();
    let s1 = store.begin_search();
    store.insert(s1, &gid("catalog"), &[entry("old-catalog", 10)]);
    let s2 = store.begin_search();
    store.insert(s2, &gid("gadget-a"), &[entry("shared", 200)]);
    store.insert(
        s1,
        &gid("gadget-a"),
        &[entry("shared", 100), entry("old-only", 5)],
    );

    let shared = store
        .get(&address("gadget-a", "shared"))
        .expect("s2 entry present");
    assert_eq!(shared.score, 200, "s1 must not overwrite s2's entry");
    assert!(store.get(&address("gadget-a", "old-only")).is_none());
    assert!(store.get(&address("catalog", "old-catalog")).is_none());
}

#[test]
fn same_id_different_sources_stored_independently() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert(generation, &gid("gadget-a"), &[entry("shared-id", 100)]);
    store.insert(generation, &gid("gadget-b"), &[entry("shared-id", 200)]);
    let a = store
        .get(&address("gadget-a", "shared-id"))
        .expect("a present");
    let b = store
        .get(&address("gadget-b", "shared-id"))
        .expect("b present");
    assert_eq!(a.score, 100);
    assert_eq!(b.score, 200);
}

#[test]
fn insert_overwrites_previous_entries_for_same_key() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    store.insert(generation, &gid("gadget-a"), &[entry("e1", 100)]);
    store.insert(generation, &gid("gadget-a"), &[entry("e1", 999)]);
    let e = store.get(&address("gadget-a", "e1")).expect("e1 present");
    assert_eq!(e.score, 999);
}

#[test]
fn action_commands_round_trip() {
    let store = EntryStore::new();
    let generation = store.begin_search();
    let mut e = entry("e1", 50);
    e.actions =
        EntryActions::new().primary("Open", r#"{"OpenUrl":"https://example.com"}"#.to_string());
    store.insert(generation, &gid("gadget-a"), &[e]);
    let retrieved = store.get(&address("gadget-a", "e1")).expect("e1 present");
    assert_eq!(
        retrieved.actions.primary.map(|a| a.command).as_deref(),
        Some(r#"{"OpenUrl":"https://example.com"}"#)
    );
}

// ---- the inline view's slot ----------------------------

fn commands(primary: &str) -> EntryActions {
    EntryActions::new().primary("Do", primary.to_owned())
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
    let mut row = entry("answer", 1);
    row.actions = commands("row-command");
    store.insert(generation, &gid("calc"), &[row]);
    store.insert_inline(
        generation,
        &gid("calc"),
        "answer",
        7,
        commands("inline-command"),
    );

    assert_eq!(
        store
            .get(&address("calc", "answer"))
            .expect("the row stays")
            .actions
            .primary,
        Some(crate::host_api::commands::types::Action::labeled(
            "Do",
            "row-command".to_owned()
        ))
    );
    assert_eq!(
        store.inline_command(&gid("calc"), "answer", 7, Slot::Primary),
        Ok("inline-command".to_owned())
    );
}
