// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What follows a crash of a gadget: it is started again, as often as ADR 115
//! allows, and then turned off.

use crate::GadgetHost;
use crate::lifecycle::SlotChange;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::gadget_contract::CrashHook;
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore;

use torchsnap_gadget_runtime::runtime::clock::Clock;

/// How many crashes within [`CRASH_WINDOW`] end in a restart. The next one
/// turns the gadget off.
const RESTARTS_PER_WINDOW: usize = 3;

const CRASH_WINDOW: Duration = Duration::from_secs(60 * 60);

/// What follows a crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterCrash {
    Restart,
    TurnOff,
}

/// The crashes of one gadget in the last hour.
pub(crate) struct CrashLimit {
    clock: Arc<dyn Clock>,
    recent: Mutex<Vec<Instant>>,
}

impl CrashLimit {
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            recent: Mutex::default(),
        }
    }

    /// Record a crash and say what follows it.
    pub(crate) fn record_crash(&self) -> AfterCrash {
        let now = self.clock.now();
        let mut recent = self.lock();
        recent.retain(|crash| now.saturating_duration_since(*crash) < CRASH_WINDOW);
        recent.push(now);
        if recent.len() <= RESTARTS_PER_WINDOW {
            AfterCrash::Restart
        } else {
            AfterCrash::TurnOff
        }
    }

    /// Start the count at zero.
    pub(crate) fn reset(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Instant>> {
        self.recent.lock().expect("no panic while the lock is held")
    }
}

/// What of a slot the crash hook reads and sets.
pub(crate) struct CrashHookState {
    pub(crate) enabled: Arc<AtomicBool>,
    pub(crate) running: Arc<AtomicBool>,
    pub(crate) shutting_down: Arc<AtomicBool>,
    pub(crate) restart_due: Arc<AtomicBool>,
    pub(crate) crashes: Arc<CrashLimit>,
    pub(crate) restarts: mpsc::UnboundedSender<GadgetId>,
}

/// What the host does when the gadget `id` reports that it crashed and
/// tore itself down. The host asks for the gadget to be started again,
/// as often as [`CrashLimit`] allows, and the gadget stays active
/// meanwhile, so its shortcuts stay registered. After that the gadget is
/// off until the user retries it or the app starts again, and the cause is
/// kept for the launcher notice and Settings. The stored switch is the
/// user's choice and stays as it is. Returns whether the gadget was turned
/// off.
///
/// A gadget the user turned off meanwhile is already off: it crashed
/// while being switched off, and nothing is recorded.
pub(crate) fn crash_hook(
    id: GadgetId,
    state: CrashHookState,
    status: Arc<GadgetStatusStore>,
    shortcut_signal: mpsc::Sender<()>,
) -> CrashHook {
    Arc::new(move |cause| {
        // The app is exiting, so there is nothing to restart or to report.
        if state.shutting_down.load(Ordering::SeqCst) {
            return false;
        }
        if !state.enabled.load(Ordering::SeqCst) {
            return false;
        }
        if state.crashes.record_crash() == AfterCrash::Restart {
            state.restart_due.store(true, Ordering::SeqCst);
            state.running.store(false, Ordering::SeqCst);
            // The new instance starts without the problem the old one
            // reported.
            status.set_problem(&id, None);
            // This thread is inside the gadget's call, and a start may
            // wait for the slot's lock, so the host starts it elsewhere.
            torchsnap_base::best_effort::discard(
                state.restarts.send(id.clone()),
                "the receiver goes only with the host",
            );
            return false;
        }

        if state
            .enabled
            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }
        state.running.store(false, Ordering::SeqCst);
        status.crashed(&id, cause);
        // The queued restart finds the gadget off and starts nothing. Once
        // delivered, the slot notes that the gadget no longer runs, which
        // takes its inline view off the screen.
        torchsnap_base::best_effort::discard(
            state.restarts.send(id.clone()),
            "the receiver goes only with the host",
        );

        // The reactor registered this gadget's shortcuts at startup.
        torchsnap_base::best_effort::discard(
            shortcut_signal.try_send(()),
            "a full or closed channel means the signal is pending or moot",
        );
        true
    })
}

impl GadgetHost {
    /// Queues [`SlotChange::Restart`] for each gadget a crash hook hands
    /// over, as at launch. A crash before this call waits in the channel.
    pub(crate) fn listen_for_restarts(self: &Arc<Self>) {
        let mut restarts = self
            .restart_rx
            .lock()
            .expect("restart_rx not poisoned")
            .take()
            .expect("start_gadgets called exactly once");
        let host = Arc::downgrade(self);
        torchsnap_base::runtime::spawn(async move {
            while let Some(id) = restarts.recv().await {
                let Some(host) = host.upgrade() else {
                    break;
                };
                if let Some(index) = host.slots.iter().position(|slot| *slot.gadget.id() == id) {
                    host.queue_change(index, SlotChange::Restart, serde_json::Value::Null);
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "crash_tests.rs"]
mod tests;
