// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The end of a running instance: what `disable` and a quit do.

use super::*;

/// The waits of a disable that meets a running call.
#[derive(Clone, Copy)]
pub(super) struct TeardownTimes {
    /// For the running call to finish by itself: as long as a gadget has to
    /// tear down, which a quit waits for as well.
    pub(super) idle_wait: std::time::Duration,
    /// For it to stop after it was cut.
    pub(super) abort_wait: std::time::Duration,
}

impl Default for TeardownTimes {
    fn default() -> Self {
        Self {
            idle_wait: crate::runtime::limits::TEARDOWN_LIMIT,
            abort_wait: std::time::Duration::from_secs(1),
        }
    }
}

impl WasmGadgetBridge {
    /// Takes the instance down, waiting for a running call no longer than
    /// `deadline` before it is cut.
    pub(super) fn tear_down_by(&self, deadline: std::time::Instant) {
        // Out of the slot first: a call that the cut stops below is then
        // not the crash of the instance the slot holds.
        let lane = self.slot.lane();
        let Some(instance) = self.take_instance() else {
            return;
        };

        // A direct call (a search) is no job of the lane, so the instance is
        // asked as well.
        let quiet = |limit: std::time::Duration| {
            let until = std::time::Instant::now() + limit;
            let lane_idle = lane.as_ref().is_none_or(|lane| lane.wait_idle(limit));
            let calls_over =
                instance.wait_no_calls(until.saturating_duration_since(std::time::Instant::now()));
            lane_idle && calls_over
        };
        // A call that has run this long will not end in the few seconds a
        // quit would wait for it, whether a lane call or a direct one.
        let wait = if instance
            .running_for()
            .is_some_and(|spent| spent > self.busy_times.cut_at_once)
        {
            std::time::Duration::ZERO
        } else {
            self.teardown_times
                .idle_wait
                .min(deadline.saturating_duration_since(std::time::Instant::now()))
        };
        let stopped = quiet(wait);
        if !stopped {
            instance.abort();
            quiet(self.teardown_times.abort_wait);
        }

        // A call that was cut ends the teardown without the gadget's
        // `disable`, also when it stopped in time after the cut.
        if stopped {
            // The lane closed when the instance left the slot, so its views
            // hear their `close` here, straight on the instance, before the
            // gadget's own `disable`.
            for session in lane
                .as_ref()
                .map(|lane| lane.take_owed_closes())
                .unwrap_or_default()
            {
                // A close that fails left a record; one that trapped
                // poisoned the store, and the next call says so.
                if instance
                    .ui_close(session, crate::runtime::limits::CallClass::Teardown)
                    .is_err()
                {
                    break;
                }
            }
            torchsnap_base::best_effort::discard(
                instance.disable(),
                "the instance records its own failures in the console",
            );
            instance.clear_caps();
        } else {
            self.log(
                Level::Warn,
                "gadget.disable",
                "Turned the gadget off although it did not stop in time".to_owned(),
            );
            // A call that ignored the cut still holds the store, and
            // clearing the capabilities waits for it. The thread that
            // waits is left behind when the wait is over.
            let (done, finished) = std::sync::mpsc::channel();
            let stuck = Arc::clone(&instance);
            std::thread::spawn(move || {
                stuck.clear_caps();
                torchsnap_base::best_effort::discard(done.send(()), "the disable gave up waiting");
            });
            torchsnap_base::best_effort::discard(
                finished.recv_timeout(self.teardown_times.abort_wait),
                "a stuck call keeps the capabilities until it ends",
            );
        }

        self.slot.release_component();
    }
}
