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
use crate::search::current_search::OnScreen;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
#[cfg(test)]
use torchsnap_gadget_runtime::gadget_notes::GadgetNotes;
use torchsnap_gadget_services::host_api::commands::types::{
    InlineAnswer, InlineView, SearchMessage,
};
use torchsnap_gadget_services::host_api::search_order::SearchGeneration;
use torchsnap_ui_kit::Slot;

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

/// The inline view of one search, and what decides which one that is.
///
/// The one on screen is kept apart from the rows: a row whose id equals the
/// inline's key must neither replace nor run the other's command.
#[derive(Default)]
pub(super) struct InlineChoice {
    pool: InlinePool,
    /// The winner the launcher was last told about, with its serial.
    pub(super) shown: Option<(u64, Arc<InlineOffer>)>,
    /// A message about the inline was sent in this search.
    sent: bool,
}

/// Why an inline action cannot run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InlineUnresolved {
    /// The inline on screen is another one, or none: the key press meant
    /// an earlier view.
    Stale,
    /// The inline has no action in that slot.
    EmptySlot,
}

impl InlineChoice {
    /// The command behind `slot` of the inline view `(owner, key, serial)`,
    /// if that is the one on screen.
    pub(super) fn command(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
    ) -> Result<String, InlineUnresolved> {
        let (_, shown) = self
            .shown
            .as_ref()
            .filter(|(held, offer)| *held == serial && &offer.owner == owner && offer.key == key)
            .ok_or(InlineUnresolved::Stale)?;
        shown
            .actions
            .iter()
            .find(|(filled, _)| *filled == slot)
            .map(|(_, action)| action.command.clone())
            .ok_or(InlineUnresolved::EmptySlot)
    }
}

impl GadgetHost {
    #[cfg(test)]
    fn set_notes_clock(&mut self, clock: Arc<dyn torchsnap_gadget_runtime::runtime::clock::Clock>) {
        self.notes = GadgetNotes::new(clock);
    }

    /// Take in what `source`'s answer says about its inline view, and
    /// send the launcher what it needs for it: a note when the view was
    /// refused, and the new winner when the winner changed. `refreshed`
    /// marks an answer to a refresh, whose change of winner the user may
    /// not have expected. An answer of an older search changes nothing and
    /// sends nothing.
    pub(super) fn update_inline(
        &self,
        generation: SearchGeneration,
        source: &GadgetId,
        answer: Option<InlineAnswer>,
        refreshed: bool,
    ) {
        let (offer, note) = match answer {
            None => (None, None),
            Some(InlineAnswer::Offer(offer)) => (Some(*offer), None),
            Some(InlineAnswer::Refused(reason)) => {
                (None, self.notes.note(source.as_str(), &reason))
            }
        };
        self.current.of(generation, |on_screen| {
            if let Some(note) = note {
                on_screen.send(SearchMessage::Note {
                    gadget: source.clone(),
                    text: note.text,
                });
            }
            self.offer_inline(on_screen, source, offer, refreshed);
        });
    }

    /// Set or take back the offer of `source` and tell the launcher when the
    /// winner changed.
    ///
    /// The winner goes out under the lock that picked it. A refresh and the
    /// fan-out pick winners one after the other, and their messages must
    /// reach the launcher in that order, or the launcher shows a view the
    /// host no longer holds. The sink is a channel send that does not wait.
    fn offer_inline(
        &self,
        on_screen: &mut OnScreen,
        source: &GadgetId,
        offer: Option<InlineOffer>,
        refreshed: bool,
    ) {
        // An answer that was under way when its gadget stopped offers
        // nothing. Read under the lock of the search: either the withdrawal
        // of the stopped gadget comes after and takes the offer out, or it
        // came before and the switch reads as off here.
        let offer = offer.filter(|_| self.enabled_slot(source).is_some());
        let inline = &mut on_screen.inline;
        inline.pool.offer(source, offer);
        let winner = inline.pool.winner(|id| self.is_bundled(id)).cloned();
        if winner.as_ref() == inline.shown.as_ref().map(|(_, offer)| offer) {
            return;
        }
        inline.sent = true;
        inline.shown = winner.map(|winner| (self.current.next_inline_serial(), winner));
        let view = inline.shown.as_ref().map(|(serial, winner)| InlineView {
            serial: *serial,
            offer: Arc::clone(winner),
            refreshed,
        });
        on_screen.send(SearchMessage::Inline(view));
    }

    /// `gadget_id` stopped running: its offer leaves the search on screen,
    /// and the launcher hears about the winner that follows, as after a
    /// refresh, since no key press changed it.
    pub(super) fn withdraw_inline(&self, gadget_id: &GadgetId) {
        self.current.while_shown(|on_screen| {
            self.offer_inline(on_screen, gadget_id, None, true);
        });
    }

    /// The search of `generation` is done: the launcher still waits for
    /// the definitive word on the inline view when nothing was sent. The
    /// word goes out under the lock of the search, as in `offer_inline`, so
    /// a refresh that picks a winner after it cannot be overtaken by it.
    pub(super) fn finish_inline(&self, generation: SearchGeneration) {
        self.current.of(generation, |on_screen| {
            if !on_screen.inline.sent {
                on_screen.inline.sent = true;
                on_screen.send(SearchMessage::Inline(None));
            }
        });
    }
}

#[cfg(test)]
#[path = "inline_view_tests.rs"]
mod tests;
