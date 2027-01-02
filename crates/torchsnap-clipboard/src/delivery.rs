// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one way a change reaches the callback of a watch.

use crate::{ClipboardChange, OnChange};
use std::sync::{Mutex, PoisonError};

/// Hands changes to the callback of one watch, in the order of their
/// events, and never after the watch stopped.
///
/// The callback runs under the lock. That makes `stop` wait for a running
/// callback, and it serialises the callback across the reader threads of
/// data-control, where each change is read on a thread of its own.
pub(crate) struct Delivery {
    state: Mutex<DeliveryState>,
}

struct DeliveryState {
    /// `None` once the watch stopped.
    on_change: Option<OnChange>,
    newest_delivered: Option<u64>,
}

impl Delivery {
    pub(crate) fn new(on_change: OnChange) -> Self {
        Delivery {
            state: Mutex::new(DeliveryState {
                on_change: Some(on_change),
                newest_delivered: None,
            }),
        }
    }

    /// Calls the callback with `change` unless a change with a higher
    /// `sequence` was delivered already, or the watch stopped. The watch
    /// thread numbers its events in the order they arrive, so a slow read
    /// that ends after a newer change was delivered cannot become the
    /// newest entry of the history.
    pub(crate) fn deliver(&self, sequence: u64, change: ClipboardChange) {
        // A callback that panicked on a data-control reader thread poisons
        // the lock; the next change still goes to it.
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let state = &mut *state;
        let Some(on_change) = state.on_change.as_mut() else {
            return;
        };
        if let Some(newest) = state.newest_delivered
            && newest > sequence
        {
            log::debug!(
                change = sequence, newer = newest; "Dropped clipboard change {sequence}: the newer change {newest} was already delivered"
            );
            return;
        }
        state.newest_delivered = Some(sequence);
        on_change(change);
    }

    /// Takes the callback under the lock, so no call starts afterwards and
    /// a running call has returned when this returns.
    pub(crate) fn stop(&self) {
        let callback = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_change
            .take();
        drop(callback);
    }
}

#[cfg(test)]
#[path = "delivery_tests.rs"]
mod tests;
