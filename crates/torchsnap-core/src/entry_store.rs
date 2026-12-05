// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Entry Store
//
// Holds the `ScoredEntry` values from the most recent search
// cycle so `GadgetHost::execute()` can look up the full entry
// by `(source, entry_id)` and pass it to the gadget.
//
// Write path: `GadgetHost::search()` starts a generation with
// `begin_search()` and inserts each gadget's results as they
// arrive. Every keystroke starts a new `search()` without
// cancelling the previous one, so results of an older search
// can still arrive after a newer one has begun. Each insert
// carries the generation it was produced for, and the store
// drops inserts from any generation but the current one.
//
// Read path: `GadgetHost::execute()` on a `spawn_blocking`
// thread looks up the entry to pass to the gadget.
//
// `RwLock` matches this single-writer / rare-reader pattern
// without pulling in a concurrent map dependency. The
// generation lives under the same lock as the map, so the
// check and the insert cannot interleave with a new search.
// =========================================================

use std::collections::HashMap;
use std::sync::RwLock;

use crate::commands::types::{EntryActions, ScoredEntry, Slot};

/// Identifies one `search()` call. Returned by
/// [`EntryStore::begin_search`] and passed back with every
/// insert for that search.
/// A later search has a greater generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchGeneration(u64);

/// Where a call of a gadget's `search` stands among the searches of the
/// host, so a gadget that answers one call at a time can skip a call that a
/// newer one overtook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchOrder {
    /// A call outside the host's searches, such as a test's: it is never
    /// skipped, and it skips no other call.
    Latest,
    /// A call for the search `generation`. `sequence` orders the calls of
    /// one generation: the keystroke search before its refreshes, and two
    /// refreshes by when the host made them.
    Host {
        generation: SearchGeneration,
        sequence: u64,
    },
}

/// The one inline view on screen, kept apart from the rows: a row whose
/// id equals the inline's key must neither replace nor run the other's
/// command.
struct InlineSlot {
    owner: String,
    key: String,
    serial: u64,
    actions: EntryActions,
}

/// Why an inline action cannot run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineUnresolved {
    /// The inline on screen is another one, or none: the key press meant
    /// an earlier view.
    Stale,
    /// The inline has no action in that slot.
    EmptySlot,
}

struct Inner {
    generation: SearchGeneration,
    entries: HashMap<(String, String), ScoredEntry>,
    inline: Option<InlineSlot>,
}

pub struct EntryStore {
    inner: RwLock<Inner>,
}

impl Default for EntryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl EntryStore {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(Inner {
                generation: SearchGeneration(0),
                entries: HashMap::new(),
                inline: None,
            }),
        }
    }

    /// Start a new search: clear all entries and make the
    /// returned generation the only one whose inserts are kept.
    pub fn begin_search(&self) -> SearchGeneration {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        inner.generation = SearchGeneration(inner.generation.0 + 1);
        inner.entries.clear();
        inner.inline = None;
        inner.generation
    }

    /// Whether `generation` is the one search whose inserts are kept.
    pub fn is_current(&self, generation: SearchGeneration) -> bool {
        self.inner
            .read()
            .expect("entry store not poisoned")
            .generation
            == generation
    }

    /// Insert entries for a given source, produced by the search
    /// of `generation`. Dropped when a newer search has started.
    pub fn insert(&self, generation: SearchGeneration, source: &str, entries: &[ScoredEntry]) {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        if inner.generation != generation {
            return;
        }
        for entry in entries {
            inner
                .entries
                .insert((source.to_string(), entry.id.clone()), entry.clone());
        }
    }

    /// Keep the actions of the inline view that wins now, produced by the
    /// search of `generation`. Replaces the one before it. Dropped when a
    /// newer search has started.
    pub fn insert_inline(
        &self,
        generation: SearchGeneration,
        owner: &str,
        key: &str,
        serial: u64,
        actions: EntryActions,
    ) {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        if inner.generation != generation {
            return;
        }
        inner.inline = Some(InlineSlot {
            owner: owner.to_owned(),
            key: key.to_owned(),
            serial,
            actions,
        });
    }

    /// Forget the inline view of the search of `generation`: no gadget
    /// offers one any more.
    pub fn clear_inline(&self, generation: SearchGeneration) {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        if inner.generation == generation {
            inner.inline = None;
        }
    }

    /// The command behind `slot` of the inline view `(owner, key, serial)`,
    /// if that is the one on screen.
    pub fn inline_command(
        &self,
        owner: &str,
        key: &str,
        serial: u64,
        slot: Slot,
    ) -> Result<String, InlineUnresolved> {
        let inner = self.inner.read().expect("entry store not poisoned");
        let shown = inner
            .inline
            .as_ref()
            .filter(|inline| inline.owner == owner && inline.key == key && inline.serial == serial)
            .ok_or(InlineUnresolved::Stale)?;
        shown
            .actions
            .iter()
            .find(|(filled, _)| *filled == slot)
            .map(|(_, action)| action.command.clone())
            .ok_or(InlineUnresolved::EmptySlot)
    }

    /// Look up an entry by `(source, entry_id)`. Returns a
    /// clone — the caller owns the returned value and the
    /// store lock is released immediately.
    pub fn get(&self, source: &str, entry_id: &str) -> Option<ScoredEntry> {
        let inner = self.inner.read().expect("entry store not poisoned");
        inner
            .entries
            .get(&(source.to_string(), entry_id.to_string()))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::types::{EntryActions, Slot};
    use crate::unicode::Utf16Positions;

    fn entry(id: &str, score: u32) -> ScoredEntry {
        ScoredEntry {
            id: id.to_string(),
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
        store.insert(generation, "gadget-a", &[entry("e1", 100), entry("e2", 50)]);
        let e1 = store.get("gadget-a", "e1").expect("e1 present");
        assert_eq!(e1.id, "e1");
        assert_eq!(e1.score, 100);
        let e2 = store.get("gadget-a", "e2").expect("e2 present");
        assert_eq!(e2.id, "e2");
        assert_eq!(e2.score, 50);
    }

    #[test]
    fn get_returns_none_for_missing_entry() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert(generation, "gadget-a", &[entry("e1", 100)]);
        assert!(store.get("gadget-a", "missing").is_none());
    }

    #[test]
    fn get_returns_none_for_missing_source() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert(generation, "gadget-a", &[entry("e1", 100)]);
        assert!(store.get("other-gadget", "e1").is_none());
    }

    #[test]
    fn begin_search_empties_the_store() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert(generation, "gadget-a", &[entry("e1", 100)]);
        store.begin_search();
        assert!(store.get("gadget-a", "e1").is_none());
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
        store.insert(old, "gadget-a", &[entry("e1", 100)]);
        assert!(store.get("gadget-a", "e1").is_none());
    }

    // The interleaving of two overlapping searches: S1 starts, S2
    // starts and clears, then a slow gadget's S1 results arrive
    // after S2's. Only S2's entries may remain.
    #[test]
    fn overlapping_searches_keep_only_the_newer_results() {
        let store = EntryStore::new();
        let s1 = store.begin_search();
        store.insert(s1, "catalog", &[entry("old-catalog", 10)]);
        let s2 = store.begin_search();
        store.insert(s2, "gadget-a", &[entry("shared", 200)]);
        store.insert(
            s1,
            "gadget-a",
            &[entry("shared", 100), entry("old-only", 5)],
        );

        let shared = store.get("gadget-a", "shared").expect("s2 entry present");
        assert_eq!(shared.score, 200, "s1 must not overwrite s2's entry");
        assert!(store.get("gadget-a", "old-only").is_none());
        assert!(store.get("catalog", "old-catalog").is_none());
    }

    #[test]
    fn same_id_different_sources_stored_independently() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert(generation, "gadget-a", &[entry("shared-id", 100)]);
        store.insert(generation, "gadget-b", &[entry("shared-id", 200)]);
        let a = store.get("gadget-a", "shared-id").expect("a present");
        let b = store.get("gadget-b", "shared-id").expect("b present");
        assert_eq!(a.score, 100);
        assert_eq!(b.score, 200);
    }

    #[test]
    fn insert_overwrites_previous_entries_for_same_key() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert(generation, "gadget-a", &[entry("e1", 100)]);
        store.insert(generation, "gadget-a", &[entry("e1", 999)]);
        let e = store.get("gadget-a", "e1").expect("e1 present");
        assert_eq!(e.score, 999);
    }

    #[test]
    fn action_commands_round_trip() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        let mut e = entry("e1", 50);
        e.actions =
            EntryActions::new().primary("Open", r#"{"OpenUrl":"https://example.com"}"#.to_string());
        store.insert(generation, "gadget-a", &[e]);
        let retrieved = store.get("gadget-a", "e1").expect("e1 present");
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
        store.insert_inline(generation, "calc", "answer", 7, commands("copy"));
        assert_eq!(
            store.inline_command("calc", "answer", 7, Slot::Primary),
            Ok("copy".to_owned())
        );
    }

    #[test]
    fn an_empty_slot_is_named_apart_from_a_stale_inline() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert_inline(generation, "calc", "answer", 7, commands("copy"));
        assert_eq!(
            store.inline_command("calc", "answer", 7, Slot::Secondary),
            Err(InlineUnresolved::EmptySlot)
        );
    }

    #[test]
    fn another_serial_key_or_owner_finds_nothing() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert_inline(generation, "calc", "answer", 7, commands("copy"));
        for (owner, key, serial) in [
            ("calc", "answer", 6),
            ("calc", "other", 7),
            ("other", "answer", 7),
        ] {
            assert_eq!(
                store.inline_command(owner, key, serial, Slot::Primary),
                Err(InlineUnresolved::Stale),
                "{owner} {key} {serial}"
            );
        }
    }

    #[test]
    fn a_newer_winner_replaces_the_slot() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        store.insert_inline(generation, "calc", "answer", 7, commands("old"));
        store.insert_inline(generation, "other", "x", 8, commands("new"));
        assert_eq!(
            store.inline_command("calc", "answer", 7, Slot::Primary),
            Err(InlineUnresolved::Stale)
        );
        assert_eq!(
            store.inline_command("other", "x", 8, Slot::Primary),
            Ok("new".to_owned())
        );
    }

    #[test]
    fn a_new_search_and_an_old_generation_drop_the_inline() {
        let store = EntryStore::new();
        let old = store.begin_search();
        store.insert_inline(old, "calc", "answer", 7, commands("copy"));
        let current = store.begin_search();
        assert_eq!(
            store.inline_command("calc", "answer", 7, Slot::Primary),
            Err(InlineUnresolved::Stale)
        );
        store.insert_inline(old, "calc", "answer", 8, commands("late"));
        assert_eq!(
            store.inline_command("calc", "answer", 8, Slot::Primary),
            Err(InlineUnresolved::Stale),
            "the older search's inline arrived too late"
        );
        store.insert_inline(current, "calc", "answer", 9, commands("now"));
        assert!(
            store
                .inline_command("calc", "answer", 9, Slot::Primary)
                .is_ok()
        );
    }

    #[test]
    fn clearing_the_inline_forgets_it_only_for_its_own_search() {
        let store = EntryStore::new();
        let old = store.begin_search();
        let current = store.begin_search();
        store.insert_inline(current, "calc", "answer", 7, commands("copy"));

        store.clear_inline(old);
        assert!(
            store
                .inline_command("calc", "answer", 7, Slot::Primary)
                .is_ok(),
            "an older search's clear arrives too late"
        );

        store.clear_inline(current);
        assert_eq!(
            store.inline_command("calc", "answer", 7, Slot::Primary),
            Err(InlineUnresolved::Stale)
        );
    }

    #[test]
    fn a_row_with_the_inlines_key_is_a_different_entry() {
        let store = EntryStore::new();
        let generation = store.begin_search();
        let mut row = entry("answer", 1);
        row.actions = commands("row-command");
        store.insert(generation, "calc", &[row]);
        store.insert_inline(generation, "calc", "answer", 7, commands("inline-command"));

        assert_eq!(
            store
                .get("calc", "answer")
                .expect("the row stays")
                .actions
                .primary,
            Some(crate::commands::types::Action::labeled(
                "Do",
                "row-command".to_owned()
            ))
        );
        assert_eq!(
            store.inline_command("calc", "answer", 7, Slot::Primary),
            Ok("inline-command".to_owned())
        );
    }
}
