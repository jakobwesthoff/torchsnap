// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::actions::{records_use, resolve_and_record_use};
use crate::search::{EntryStore, Unresolved};
use crate::test_support::mock_gadget::{keep_answer, scored_entry, store_with_entry};
use torchsnap_gadget_manifest::test_support::entry as address;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{EntryRef, ItemId};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_ui_kit::{Actions, Slot};

// ---- resolve_and_record_use -------------------------------

fn store_with_settings_entry() -> EntryStore {
    store_with_entry(
        Actions::new()
            .primary("Join", "join".to_string())
            .open_settings("settings".to_string()),
    )
}

/// The score of one row of a result list, 0 when it has none.
fn score_of(frecency: &FrecencyStore, row: &EntryRef) -> u32 {
    let scores = frecency.scores(&row.gadget, &[&row.item]);
    scores.get(&row.item).copied().unwrap_or(0)
}

#[test]
fn running_an_action_records_a_use() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = store_with_settings_entry();

    let command =
        resolve_and_record_use(&store, &frecency, &address("gadget-a", "e1"), Slot::Primary);

    assert_eq!(command, Ok("join".to_string()));
    assert!(score_of(&frecency, &address("gadget-a", "e1")) > 0);
}

// The prefix `view:` belongs to the items of views, which the host
// records as `view:<view>:<key>`, so a result row whose key starts with
// it is not recorded: it would count for an item of a view of that name.
#[test]
fn a_result_row_in_the_prefix_of_the_views_is_not_recorded() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = EntryStore::new();
    let generation = store.begin_search();
    let mut entry = scored_entry("view:picker:a", 1);
    entry.actions = Actions::new().primary("Join", "join".to_string());
    keep_answer(&store, generation, "gadget-a", entry);

    let command = resolve_and_record_use(
        &store,
        &frecency,
        &address("gadget-a", "view:picker:a"),
        Slot::Primary,
    );

    assert_eq!(command, Ok("join".to_string()), "the action still runs");
    assert!(
        frecency
            .top_items(&gid("gadget-a"), Some("picker"), 1)
            .is_empty()
    );
    assert!(!records_use(&ItemId::new("view:picker:a")));
    assert!(records_use(&ItemId::new("picker:a")));
    assert!(
        records_use(&ItemId::new("View:a")),
        "the prefix is matched byte for byte"
    );
}

// Frecency ranks what the user runs. An id the current search did
// not return, or a slot the entry leaves empty, ran nothing.
#[test]
fn an_unresolved_action_records_nothing() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = store_with_settings_entry();

    let unknown = resolve_and_record_use(
        &store,
        &frecency,
        &address("gadget-a", "ghost"),
        Slot::Primary,
    );
    let empty = resolve_and_record_use(&store, &frecency, &address("gadget-a", "e1"), Slot::Delete);

    assert_eq!(unknown, Err(Unresolved::UnknownEntry));
    assert_eq!(empty, Err(Unresolved::EmptySlot));
    assert_eq!(score_of(&frecency, &address("gadget-a", "ghost")), 0);
    assert_eq!(score_of(&frecency, &address("gadget-a", "e1")), 0);
}

// Opening an entry's settings inspects it rather than using it.
#[test]
fn opening_settings_records_nothing() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = store_with_settings_entry();

    let command = resolve_and_record_use(
        &store,
        &frecency,
        &address("gadget-a", "e1"),
        Slot::OpenSettings,
    );

    assert_eq!(command, Ok("settings".to_string()));
    assert_eq!(score_of(&frecency, &address("gadget-a", "e1")), 0);
}
