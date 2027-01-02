// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The inline pool
//
// Every gadget of a search may offer one inline view. The launcher shows
// one: the offer with the highest score, a tie going to a bundled gadget
// and then to the lower gadget id. Offers arrive one gadget at a time and
// a gadget's refresh can replace or take back its offer, so the pool keeps
// the latest offer of every gadget and picks the winner when asked.
// =========================================================

use crate::GadgetHost;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
#[cfg(test)]
use torchsnap_gadget_runtime::gadget_notes::GadgetNotes;
use torchsnap_gadget_services::host_api::commands::types::{
    InlineAnswer, InlineView, SearchMessage,
};
use torchsnap_gadget_services::host_api::search_order::SearchGeneration;
use torchsnap_gadget_services::host_api::sinks::ResultSink;

use torchsnap_gadget_manifest::GadgetId;

use torchsnap_gadget_services::host_api::commands::types::InlineOffer;

/// The inline offers of the current search, one per gadget. An offer is
/// shared: the winner goes on to the launcher and stays the one shown
/// without its content being copied.
#[derive(Debug, Default)]
pub struct InlinePool {
    offers: BTreeMap<GadgetId, Arc<InlineOffer>>,
}

impl InlinePool {
    /// Set the offer of `gadget`, or take it back with `None`.
    pub fn offer(&mut self, gadget: &GadgetId, offer: Option<InlineOffer>) {
        match offer {
            Some(offer) => {
                self.offers.insert(gadget.clone(), Arc::new(offer));
            }
            None => {
                self.offers.remove(gadget);
            }
        }
    }

    /// The offer that wins. `is_bundled` says whether a gadget ships with
    /// the app.
    pub fn winner(&self, is_bundled: impl Fn(&GadgetId) -> bool) -> Option<&Arc<InlineOffer>> {
        // The map is ordered by gadget id, so the first of equal keys is
        // the lower id.
        self.offers
            .iter()
            .min_by_key(|(gadget, offer)| (Reverse(offer.score), !is_bundled(gadget)))
            .map(|(_, offer)| offer)
    }
}

/// The inline view on screen for the search of `generation`, and what
/// decides which one that is.
#[derive(Default)]
pub(crate) struct InlineState {
    generation: Option<SearchGeneration>,
    pool: InlinePool,
    /// The winner the launcher was last told about, with its serial.
    shown: Option<(u64, Arc<InlineOffer>)>,
    /// A message about the inline was sent in this search.
    sent: bool,
}

impl GadgetHost {
    #[cfg(test)]
    pub(crate) fn set_notes_clock(
        &mut self,
        clock: Arc<dyn torchsnap_gadget_runtime::runtime::clock::Clock>,
    ) {
        self.notes = GadgetNotes::new(clock);
    }

    fn lock_inline(&self) -> std::sync::MutexGuard<'_, InlineState> {
        self.inline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A new search starts: no gadget has offered an inline view yet.
    pub(super) fn begin_inline(&self, generation: SearchGeneration) {
        *self.lock_inline() = InlineState {
            generation: Some(generation),
            ..InlineState::default()
        };
    }

    /// Take in what `source`'s answer says about its inline view, and
    /// send the launcher what it needs for it: a note when the view was
    /// refused, and the new winner when the winner changed. `refreshed`
    /// marks an answer to a refresh, whose change of winner the user may
    /// not have expected. Returns whether `sink` was closed.
    ///
    /// The winner goes out while the inline lock is held. A refresh and
    /// the fan-out pick winners one after the other, and their messages
    /// must reach the launcher in that order, or the launcher shows a view
    /// the host no longer holds. The sink is a channel send that does not
    /// wait.
    pub(crate) fn update_inline(
        &self,
        generation: SearchGeneration,
        source: &GadgetId,
        answer: Option<InlineAnswer>,
        refreshed: bool,
        sink: &dyn ResultSink,
    ) -> bool {
        let mut closed = false;
        let offer = match answer {
            None => None,
            Some(InlineAnswer::Offer(offer)) => Some(*offer),
            Some(InlineAnswer::Refused(reason)) => {
                if let Some(note) = self.notes.note(source.as_str(), &reason) {
                    closed |= sink
                        .send(SearchMessage::Note {
                            gadget: source.clone(),
                            text: note.text,
                        })
                        .is_err();
                }
                None
            }
        };

        let mut state = self.lock_inline();
        if state.generation != Some(generation) {
            return closed;
        }
        // An answer that was under way when its gadget stopped offers
        // nothing. Read under the inline lock: either the withdrawal of the
        // stopped gadget comes after and takes the offer out, or it came
        // before and the switch reads as off here.
        let offer = offer.filter(|_| self.active_slot(source).is_some());
        state.pool.offer(source, offer);
        let winner = state.pool.winner(|id| self.is_bundled(id)).cloned();
        if winner.as_ref() == state.shown.as_ref().map(|(_, offer)| offer) {
            return closed;
        }
        state.sent = true;
        let message = match winner {
            Some(winner) => {
                let serial = self
                    .next_inline_serial
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.entry_store.insert_inline(
                    generation,
                    &winner.owner,
                    &winner.key,
                    serial,
                    winner.actions.clone(),
                );
                state.shown = Some((serial, winner.clone()));
                SearchMessage::Inline(Some(InlineView {
                    serial,
                    offer: winner,
                    refreshed,
                }))
            }
            None => {
                state.shown = None;
                // A key press on its way for the withdrawn view must find
                // no command to run.
                self.entry_store.clear_inline(generation);
                SearchMessage::Inline(None)
            }
        };
        closed | sink.send(message).is_err()
    }

    /// `gadget_id` stopped running: its offer leaves the search on screen,
    /// and the launcher hears about the winner that follows, as after a
    /// refresh, since no key press changed it.
    pub(crate) fn withdraw_inline(&self, gadget_id: &GadgetId) {
        let Some((generation, sink)) = self.refresh.active() else {
            return;
        };
        if self.update_inline(generation, gadget_id, None, true, sink.as_ref()) {
            self.refresh.end(&sink);
        }
    }

    /// The search of `generation` is done: the launcher still waits for
    /// the definitive word on the inline view when nothing was sent. The
    /// word goes out under the inline lock, as in `update_inline`, so a
    /// refresh that picks a winner after it cannot be overtaken by it.
    /// Returns whether `sink` was closed.
    pub(super) fn finish_inline(
        &self,
        generation: SearchGeneration,
        sink: &dyn ResultSink,
    ) -> bool {
        let mut state = self.lock_inline();
        if state.generation != Some(generation) || state.sent {
            return false;
        }
        state.sent = true;
        sink.send(SearchMessage::Inline(None)).is_err()
    }
}

#[cfg(test)]
#[path = "inline_view_tests.rs"]
mod tests;
