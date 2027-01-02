// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The search on screen
//
// Every keystroke starts a search without cancelling the one before, so
// answers of an older search still arrive. What the host holds about the
// search on screen stands behind one lock, and a new search replaces all
// of it in one step. Whatever writes to it names the generation it was
// produced for and is dropped once that is an older one.
//
// The lock order is a gadget slot's `lifecycle`, then this lock, then
// `bundled_dev_ids`. No gadget is called while this lock is held.
// =========================================================

use crate::search::entry_store::{EntryStore, Unresolved};
use crate::search::inline_view::{InlineChoice, InlineUnresolved};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::commands::types::{Hits, ResultSource, SearchMessage};
use torchsnap_gadget_services::host_api::search_order::SearchGeneration;
use torchsnap_gadget_services::host_api::sinks::ResultSink;
use torchsnap_ui_kit::Slot;

/// What a source was asked in the search, so a refresh asks it the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Searched {
    /// The text the source matched or the gadget's `search` got (the query
    /// without a routed prefix).
    pub query: String,
    /// The prefix that routed the search to this gadget alone.
    pub prefix: Option<String>,
}

/// What a refresh of one source needs.
pub(super) struct Ticket {
    pub generation: SearchGeneration,
    pub sink: Arc<dyn ResultSink>,
    pub searched: Searched,
}

/// The search on screen.
#[derive(Default)]
pub(super) struct OnScreen {
    generation: SearchGeneration,
    /// Where the launcher hears about the search. `None` before the first
    /// search and once the search ended: nothing more is sent. The rows and
    /// the inline view stay, as an Enter may still be under way.
    sink: Option<Arc<dyn ResultSink>>,
    /// The sources whose answer to a keystroke reached the sink.
    asked: HashMap<ResultSource, Searched>,
    /// The rows, for the Enter that follows.
    pub(super) entries: EntryStore,
    /// The inline view and the offers it was picked from.
    pub(super) inline: InlineChoice,
}

impl OnScreen {
    /// Send `message` to the launcher. A closed sink ends the search.
    pub(super) fn send(&mut self, message: SearchMessage) {
        if let Some(sink) = &self.sink
            && sink.send(message).is_err()
        {
            self.sink = None;
        }
    }
}

/// What the host holds about the search on screen.
pub(crate) struct CurrentSearch {
    on_screen: Mutex<OnScreen>,
    /// The serial of the next inline view sent. It only grows, across
    /// searches, so a serial names one showing for the life of the host.
    next_inline_serial: AtomicU64,
}

impl Default for CurrentSearch {
    fn default() -> Self {
        Self {
            on_screen: Mutex::default(),
            next_inline_serial: AtomicU64::new(1),
        }
    }
}

impl CurrentSearch {
    // A sink that panics while the lock is held must not end every later
    // search, so a poisoned lock is taken over.
    fn lock(&self) -> MutexGuard<'_, OnScreen> {
        self.on_screen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A new search is the one on screen: the rows, the inline view and what
    /// was asked of the one before are forgotten. Returns the generation its
    /// answers carry.
    pub(crate) fn begin(&self, sink: Arc<dyn ResultSink>) -> SearchGeneration {
        let mut on_screen = self.lock();
        let generation = on_screen.generation.next();
        *on_screen = OnScreen {
            generation,
            sink: Some(sink),
            ..OnScreen::default()
        };
        generation
    }

    /// The search that owns `sink` is over (its handle was dropped or the
    /// sink closed).
    pub(super) fn end(&self, sink: &Arc<dyn ResultSink>) {
        let mut on_screen = self.lock();
        if on_screen
            .sink
            .as_ref()
            .is_some_and(|held| Arc::ptr_eq(held, sink))
        {
            on_screen.sink = None;
        }
    }

    /// Whether no search began after the one of `generation`.
    pub(super) fn is_current(&self, generation: SearchGeneration) -> bool {
        self.lock().generation == generation
    }

    /// Run `change` on the search of `generation`. `None` when a newer one
    /// began, and `change` does not run.
    pub(super) fn of<R>(
        &self,
        generation: SearchGeneration,
        change: impl FnOnce(&mut OnScreen) -> R,
    ) -> Option<R> {
        let mut on_screen = self.lock();
        (on_screen.generation == generation).then(|| change(&mut on_screen))
    }

    /// Run `change` on the search on screen, unless it ended or none began.
    pub(super) fn while_shown(&self, change: impl FnOnce(&mut OnScreen)) {
        let mut on_screen = self.lock();
        if on_screen.sink.is_some() {
            change(&mut on_screen);
        }
    }

    /// Keep `hits` as the rows of `source`, in place of its earlier ones.
    pub(crate) fn insert(
        &self,
        generation: SearchGeneration,
        source: ResultSource,
        hits: Arc<Hits>,
    ) {
        self.of(generation, |on_screen| {
            on_screen.entries.insert(source, hits);
        });
    }

    /// The source's answer to a keystroke of the search of `generation`
    /// reached the sink.
    pub(super) fn record(
        &self,
        generation: SearchGeneration,
        source: &ResultSource,
        query: &str,
        prefix: Option<&str>,
    ) {
        self.of(generation, |on_screen| {
            on_screen.asked.insert(
                source.clone(),
                Searched {
                    query: query.to_owned(),
                    prefix: prefix.map(str::to_owned),
                },
            );
        });
    }

    /// The search on screen and what `source` was asked in it. `None` once
    /// the search ended.
    pub(super) fn ticket(&self, source: &ResultSource) -> Option<Ticket> {
        let on_screen = self.lock();
        Some(Ticket {
            generation: on_screen.generation,
            sink: Arc::clone(on_screen.sink.as_ref()?),
            searched: on_screen.asked.get(source)?.clone(),
        })
    }

    /// The command of the action in `slot` of the row `address`.
    pub(crate) fn command(&self, address: &EntryRef, slot: Slot) -> Result<String, Unresolved> {
        self.lock().entries.command(address, slot)
    }

    /// The command behind `slot` of the inline view `(owner, key, serial)`,
    /// if that is the one on screen.
    pub(crate) fn inline_command(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
    ) -> Result<String, InlineUnresolved> {
        self.lock().inline.command(owner, key, serial, slot)
    }

    /// The title of the row at `address`, while the search holds it.
    pub(crate) fn title(&self, address: &EntryRef) -> Option<String> {
        self.lock().entries.title(address)
    }

    /// A serial no inline view of this host had before.
    pub(super) fn next_inline_serial(&self) -> u64 {
        self.next_inline_serial.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether somebody holds the lock.
    #[cfg(test)]
    pub(super) fn is_locked(&self) -> bool {
        matches!(
            self.on_screen.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        )
    }
}

#[cfg(test)]
#[path = "current_search_tests.rs"]
mod tests;
