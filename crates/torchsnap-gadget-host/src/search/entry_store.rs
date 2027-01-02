// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Entry Store
//
// The rows of the search on screen, so `GadgetHost::execute()`
// can look up the command behind the row an `EntryRef` names.
// It keeps the batches as they were sent, shared with the
// launcher: one per source, a later one in place of the
// earlier. It walks the batches once per action.
// =========================================================

use std::sync::Arc;
use torchsnap_ui_kit::Slot;

use torchsnap_gadget_manifest::EntryRef;

use torchsnap_gadget_services::host_api::commands::types::{Hits, ResultSource};

/// The rows of one search.
#[derive(Default)]
pub(super) struct EntryStore {
    /// The rows of the search as they were sent, one batch per source.
    batches: Vec<(ResultSource, Arc<Hits>)>,
}

impl EntryStore {
    /// Keep `hits` as the rows of `source`, in place of its earlier ones.
    pub(super) fn insert(&mut self, source: ResultSource, hits: Arc<Hits>) {
        self.batches.retain(|(held, _)| *held != source);
        self.batches.push((source, hits));
    }

    /// The title of the row at `address`, while the search holds it.
    pub(super) fn title(&self, address: &EntryRef) -> Option<String> {
        self.batches
            .iter()
            .rev()
            .find_map(|(_, hits)| hits.find(address).map(|at| hits.row(at).title.to_owned()))
    }

    /// The command of the action in `slot` of the row `address`. A row
    /// that two sources hold reads as in the batch that came last.
    pub(super) fn command(&self, address: &EntryRef, slot: Slot) -> Result<String, Unresolved> {
        let (hits, at) = self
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
