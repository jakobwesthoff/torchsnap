// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Slow calls
//
// A guest call that runs past its slow time is reported, in the
// gadget's console and on its card, and reported again when it ends.
// The call goes on: only its limit stops it.
//
// The time is wall time from the moment the call took the store, not
// guest compute: a search held up five seconds in a SQL statement or a
// WASI wait is as slow for the person waiting as one that computes.
// The epoch callback cannot see that, since wasmtime runs it only at
// epoch checks in guest code, so the epoch ticker thread looks at the
// running calls on each of its ticks, which it makes while any call
// runs.
// =========================================================

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How a reported call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// The guest returned, or failed for a reason of its own.
    Returned,
    /// The host stopped it: its limit, its ceiling or a cut.
    Stopped,
}

/// Where a slow call is reported. Both reports of one call run one after
/// the other, never at once, and `ended` only after `slow`.
pub(crate) trait SlowCallReport: Send + Sync {
    /// The call `call` has run for `slow_after` and goes on; `stop_at` is
    /// its limit, not counting up to `rebuilds` more for FTS5 rebuilds.
    fn slow(&self, call: &'static str, slow_after: Duration, stop_at: Duration, rebuilds: Duration);

    /// The call reported slow ended after `took`.
    fn ended(&self, call: &'static str, took: Duration, how: Ended);
}

/// The calls of every gadget that run now, looked at by the epoch ticker.
#[derive(Default)]
pub(crate) struct SlowWatch {
    calls: Mutex<Vec<Arc<Watched>>>,
}

/// One running call.
struct Watched {
    started: Instant,
    slow_after: Duration,
    stop_at: Duration,
    rebuilds: Duration,
    call: &'static str,
    report: Arc<dyn SlowCallReport>,
    state: Mutex<WatchState>,
}

#[derive(Default)]
struct WatchState {
    warned: bool,
    ended: bool,
}

/// Watches one call until it drops, which ends the watch at that moment.
pub(crate) struct Watching {
    watch: Arc<SlowWatch>,
    entry: Arc<Watched>,
    how: Ended,
    done: bool,
}

/// Every lock here only guards plain flags and a list, so one that a
/// panic poisoned still holds a value worth reading. A panic in a report
/// must neither end the ticker thread, which every gadget's time limit
/// needs, nor turn into a second panic in a drop.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs one report and keeps a panic in it from going further.
fn contained(report: impl FnOnce()) {
    torchsnap_base::best_effort::discard(
        catch_unwind(AssertUnwindSafe(|| {
            torchsnap_base::panics::recovering(report)
        })),
        "the panic hook records a panic it sees in a recovering scope",
    );
}

impl SlowWatch {
    /// Watches a call that took the store at `started`.
    pub(crate) fn watch(
        self: &Arc<Self>,
        started: Instant,
        slow_after: Duration,
        stop_at: Duration,
        rebuilds: Duration,
        call: &'static str,
        report: Arc<dyn SlowCallReport>,
    ) -> Watching {
        let entry = Arc::new(Watched {
            started,
            slow_after,
            stop_at,
            rebuilds,
            call,
            report,
            state: Mutex::default(),
        });
        lock(&self.calls).push(Arc::clone(&entry));
        Watching {
            watch: Arc::clone(self),
            entry,
            how: Ended::Returned,
            done: false,
        }
    }

    /// Reports each call that has run past its slow time and was not
    /// reported yet. The reports run without the list's lock, so a report
    /// that takes time holds up no other call's start or end.
    pub(crate) fn look(&self, now: Instant) {
        let due: Vec<Arc<Watched>> = lock(&self.calls)
            .iter()
            .filter(|entry| now.saturating_duration_since(entry.started) >= entry.slow_after)
            .cloned()
            .collect();
        for entry in due {
            // The report runs under the call's own lock, so the call's end
            // waits for it and its `ended` cannot come first.
            let mut state = lock(&entry.state);
            if state.warned || state.ended {
                continue;
            }
            state.warned = true;
            contained(|| {
                entry
                    .report
                    .slow(entry.call, entry.slow_after, entry.stop_at, entry.rebuilds)
            });
        }
    }

    /// How many calls are watched, for tests.
    #[cfg(test)]
    fn watched(&self) -> usize {
        lock(&self.calls).len()
    }
}

impl Watching {
    /// The host stopped the call; its end is reported as a stop.
    pub(crate) fn stopped(&mut self) {
        self.how = Ended::Stopped;
    }

    /// Ends the watch at `now`. A test ends it with a made-up instant;
    /// otherwise the drop ends it.
    #[cfg(test)]
    pub(crate) fn end_at(mut self, now: Instant) {
        self.finish(now);
    }

    /// [`Watching::end_at`] that runs `before_lock` where the end is about to
    /// wait for a slow report.
    #[cfg(test)]
    fn end_at_between(mut self, now: Instant, before_lock: impl FnOnce()) {
        self.finish_with(now, before_lock);
    }

    fn finish(&mut self, now: Instant) {
        self.finish_with(now, || {});
    }

    /// [`Watching::finish`] with `before_lock` run once the call left the
    /// list and before the end waits for the call's own lock, which a slow
    /// report in flight holds.
    fn finish_with(&mut self, now: Instant, before_lock: impl FnOnce()) {
        if self.done {
            return;
        }
        self.done = true;
        lock(&self.watch.calls).retain(|entry| !Arc::ptr_eq(entry, &self.entry));
        let entry = &self.entry;
        before_lock();
        let mut state = lock(&entry.state);
        state.ended = true;
        if state.warned {
            let took = now.saturating_duration_since(entry.started);
            let how = self.how;
            contained(|| entry.report.ended(entry.call, took, how));
        }
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.finish(Instant::now());
    }
}

#[cfg(test)]
#[path = "slow_tests.rs"]
mod tests;
