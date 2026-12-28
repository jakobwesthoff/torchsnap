// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Entry Store
//
// Holds the `ScoredEntry` values from the most recent search
// cycle so `GadgetHost::execute()` can look up the full entry
// by its `EntryRef` and pass it to the gadget.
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
use torchsnap_ui_kit::{Actions, Slot};

use torchsnap_gadget_manifest::{EntryRef, GadgetId};

use crate::host_api::commands::types::ScoredEntry;

/// Identifies one `search()` call. Returned by
/// [`EntryStore::begin_search`] and passed back with every
/// insert for that search.
/// A later search has a greater generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchGeneration(u64);

/// Where a call of a gadget's `search` stands among the searches of the
/// host, so a gadget that answers one call at a time can skip a call that a
/// newer one overtook. The later call compares as greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchOrder {
    /// The search the call is made for.
    pub generation: SearchGeneration,
    /// Orders the calls of one generation: the keystroke search before its
    /// refreshes, and two refreshes by when the host made them.
    pub sequence: u64,
}

#[cfg(any(test, feature = "test-support"))]
impl SearchOrder {
    /// The order of the first search of a host, for a test that makes no
    /// other: calls that carry it are never skipped for one another.
    pub fn of_a_first_search() -> Self {
        Self {
            generation: SearchGeneration(1),
            sequence: 0,
        }
    }
}

/// The one inline view on screen, kept apart from the rows: a row whose
/// id equals the inline's key must neither replace nor run the other's
/// command.
struct InlineSlot {
    owner: GadgetId,
    key: String,
    serial: u64,
    actions: Actions<String>,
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
    entries: HashMap<EntryRef, ScoredEntry>,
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

    /// Insert the entries of `gadget`, produced by the search
    /// of `generation`. Dropped when a newer search has started.
    pub fn insert(&self, generation: SearchGeneration, gadget: &GadgetId, entries: &[ScoredEntry]) {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        if inner.generation != generation {
            return;
        }
        for entry in entries {
            inner.entries.insert(
                EntryRef::new(gadget.clone(), entry.id.clone()),
                entry.clone(),
            );
        }
    }

    /// Keep the actions of the inline view that wins now, produced by the
    /// search of `generation`. Replaces the one before it. Dropped when a
    /// newer search has started.
    pub fn insert_inline(
        &self,
        generation: SearchGeneration,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        actions: Actions<String>,
    ) {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        if inner.generation != generation {
            return;
        }
        inner.inline = Some(InlineSlot {
            owner: owner.clone(),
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
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
    ) -> Result<String, InlineUnresolved> {
        let inner = self.inner.read().expect("entry store not poisoned");
        let shown = inner
            .inline
            .as_ref()
            .filter(|inline| &inline.owner == owner && inline.key == key && inline.serial == serial)
            .ok_or(InlineUnresolved::Stale)?;
        shown
            .actions
            .iter()
            .find(|(filled, _)| *filled == slot)
            .map(|(_, action)| action.command.clone())
            .ok_or(InlineUnresolved::EmptySlot)
    }

    /// Look up an entry. Returns a clone — the caller owns the returned
    /// value and the store lock is released immediately.
    pub fn get(&self, entry: &EntryRef) -> Option<ScoredEntry> {
        let inner = self.inner.read().expect("entry store not poisoned");
        inner.entries.get(entry).cloned()
    }
}

#[cfg(test)]
#[path = "entry_store_tests.rs"]
mod tests;
