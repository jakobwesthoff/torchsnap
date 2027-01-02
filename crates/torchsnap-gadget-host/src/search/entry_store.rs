// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Entry Store
//
// Holds the rows of the most recent search, so
// `GadgetHost::execute()` can look up the command behind the row
// an `EntryRef` names. It keeps the batches as they were sent,
// shared with the launcher: one per source, a later one in place
// of the earlier.
//
// Write path: `GadgetHost::search()` starts a generation with
// `begin_search()` and inserts each source's rows as they
// arrive. Every keystroke starts a new `search()` without
// cancelling the previous one, so results of an older search
// can still arrive after a newer one has begun. Each insert
// carries the generation it was produced for, and the store
// drops inserts from any generation but the current one.
//
// Read path: `GadgetHost::execute()` on a `spawn_blocking`
// thread looks up the command to pass to the gadget. It walks the
// batches once per action.
//
// `RwLock` matches this single-writer / rare-reader pattern
// without pulling in a concurrent map dependency. The
// generation lives under the same lock as the batches, so the
// check and the insert cannot interleave with a new search.
// =========================================================

use std::sync::{Arc, RwLock};
use torchsnap_ui_kit::{Actions, Slot};

use torchsnap_gadget_manifest::{EntryRef, GadgetId};

use torchsnap_gadget_services::host_api::commands::types::{Hits, ResultSource};
use torchsnap_gadget_services::host_api::search_order::SearchGeneration;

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
    /// The rows of the search as they were sent, one batch per source.
    batches: Vec<(ResultSource, Arc<Hits>)>,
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
                generation: SearchGeneration::default(),
                batches: Vec::new(),
                inline: None,
            }),
        }
    }

    /// Start a new search: clear all entries and make the
    /// returned generation the only one whose inserts are kept.
    pub fn begin_search(&self) -> SearchGeneration {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        inner.generation = inner.generation.next();
        inner.batches.clear();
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

    /// Keep `hits` as the rows of `source`, in place of its earlier ones.
    /// Dropped when a newer search has started.
    pub fn insert(&self, generation: SearchGeneration, source: ResultSource, hits: Arc<Hits>) {
        let mut inner = self.inner.write().expect("entry store not poisoned");
        if inner.generation != generation {
            return;
        }
        inner.batches.retain(|(held, _)| *held != source);
        inner.batches.push((source, hits));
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

    /// The title of the row at `address`, while a search holds it.
    pub fn title(&self, address: &EntryRef) -> Option<String> {
        let inner = self.inner.read().expect("entry store not poisoned");
        inner
            .batches
            .iter()
            .rev()
            .find_map(|(_, hits)| hits.find(address).map(|at| hits.row(at).title.to_owned()))
    }

    /// The command of the action in `slot` of the row `address`. A row
    /// that two sources hold reads as in the batch that came last.
    pub fn command(&self, address: &EntryRef, slot: Slot) -> Result<String, Unresolved> {
        let inner = self.inner.read().expect("entry store not poisoned");
        let (hits, at) = inner
            .batches
            .iter()
            .rev()
            .find_map(|(_, hits)| hits.find(address).map(|at| (hits, at)))
            .ok_or(Unresolved::UnknownEntry)?;
        hits.row(at)
            .actions
            .iter()
            .find(|(filled, _)| *filled == slot)
            .map(|(_, action)| action.command.clone())
            .ok_or(Unresolved::EmptySlot)
    }
}

/// Why an execute request found no command to run.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unresolved {
    /// The entry is not in the current search's entry store.
    UnknownEntry,
    /// The entry has no action in the requested slot.
    EmptySlot,
}

#[cfg(test)]
#[path = "entry_store_tests.rs"]
mod tests;
