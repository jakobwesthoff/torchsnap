// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stopping every gadget when the app quits, under one deadline.

use crate::GadgetHost;
use crate::lifecycle::GadgetSlot;
use std::sync::atomic::{AtomicBool, Ordering};

/// How long a quitting app waits for the calls gadgets still run before it
/// cuts them: the time every gadget has to tear down, however it is turned
/// off.
pub(crate) const QUIT_TIMEOUT: std::time::Duration =
    torchsnap_gadget_runtime::runtime::limits::TEARDOWN_LIMIT;

impl GadgetHost {
    /// Disable all gadgets during app exit.
    pub fn disable_all(&self) {
        disable_slots(&self.slots);
    }
}

/// Disable every gadget for the exit of the app.
///
/// Every slot stops taking changes first, so nothing starts while the
/// others are disabled. The quit waits for every gadget: an `enable()`
/// still in flight holds the slot's lock and finishes before `disable()`
/// runs. A gadget that is not running has nothing to disable.
///
/// A panic in a call of one gadget, which only a bug of the host can cause,
/// is caught and recorded, and the quit goes on with the rest: left to
/// unwind, it would skip the `disable()` of every gadget after it.
pub(crate) fn disable_slots(slots: &[GadgetSlot]) {
    disable_slots_within(slots, QUIT_TIMEOUT);
}

/// `disable_slots` with `quit_wait` as the time the calls still running get
/// before they are cut.
pub(crate) fn disable_slots_within(slots: &[GadgetSlot], quit_wait: std::time::Duration) {
    for slot in slots {
        slot.shutting_down.store(true, Ordering::SeqCst);
    }
    // Every gadget starts winding down before the first one is waited for,
    // and all of them share one deadline, so a slow gadget does not add its
    // wait to the next one's.
    for slot in slots {
        quit_call(slot, "begin_shutdown", || slot.gadget.begin_shutdown());
    }
    let deadline = std::time::Instant::now() + quit_wait;
    // `running` is cleared before `disable_by` starts, so the gadget being
    // disabled is marked here for as long as that call lasts.
    let disabling: Vec<AtomicBool> = slots.iter().map(|_| AtomicBool::new(false)).collect();
    let disabling = &disabling;
    std::thread::scope(|scope| {
        // The watchdog cuts every call that still runs at the deadline, so
        // the abort windows of the gadgets overlap. The quit ends its wait
        // early by dropping `quit_done`.
        let (quit_done, quit_over) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if quit_over.recv_timeout(left) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                for (slot, disabling) in slots.iter().zip(disabling) {
                    let alive =
                        slot.running.load(Ordering::SeqCst) || disabling.load(Ordering::SeqCst);
                    if alive {
                        slot.gadget.abort_calls();
                    }
                }
            }
        });
        // Every gadget is disabled on a thread of its own, so the quit lasts
        // as long as the slowest gadget and not as long as all of them.
        let disables: Vec<_> = slots
            .iter()
            .zip(disabling)
            .map(|(slot, disabling)| scope.spawn(move || disable_slot(slot, disabling, deadline)))
            .collect();
        for disable in disables {
            torchsnap_base::best_effort::discard(
                disable.join(),
                "a panic in the gadget's calls is recorded by `quit_call`, and the others go on",
            );
        }
        drop(quit_done);
    });
}

/// Disables the gadget of `slot` for the quit: waits for the calls that
/// still run, and runs its `disable()` unless it is off already.
/// `disabling` is set for as long as the `disable()` runs, so the watchdog
/// of the quit knows a gadget in it is alive.
fn disable_slot(slot: &GadgetSlot, disabling: &AtomicBool, deadline: std::time::Instant) {
    let _lifecycle = slot
        .lifecycle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Marked before `running` is cleared, so the watchdog never
    // sees a gadget that is about to be disabled as already off.
    disabling.store(slot.running.load(Ordering::SeqCst), Ordering::SeqCst);
    if slot.running.swap(false, Ordering::SeqCst) {
        slot.enabled.store(false, Ordering::SeqCst);
        quit_call(slot, "disable", || slot.gadget.disable_by(deadline));
    }
    disabling.store(false, Ordering::SeqCst);
}

/// Run one call of the quit into `slot`'s gadget, and record a panic of it
/// on the gadget's console instead of letting it unwind.
fn quit_call(slot: &GadgetSlot, call: &str, work: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(work)
    }));
    if let Err(payload) = outcome {
        torchsnap_base::record!(
            slot.console.for_gadget(slot.gadget.id().as_str()),
            Error,
            "gadget.disable", call = call;
            "Torchsnap panicked in a call of the gadget, {call}(), while it quit: {}",
            torchsnap_base::panics::panic_message(payload.as_ref())
        );
    }
}

#[cfg(test)]
#[path = "quit_tests.rs"]
mod tests;
