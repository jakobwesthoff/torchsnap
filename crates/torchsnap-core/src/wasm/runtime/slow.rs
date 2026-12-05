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
    crate::best_effort::discard(
        catch_unwind(AssertUnwindSafe(|| crate::panics::recovering(report))),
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

    fn finish(&mut self, now: Instant) {
        if self.done {
            return;
        }
        self.done = true;
        lock(&self.watch.calls).retain(|entry| !Arc::ptr_eq(entry, &self.entry));
        let entry = &self.entry;
        #[cfg(test)]
        BEFORE_END_LOCK.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook();
            }
        });
        let mut state = lock(&entry.state);
        state.ended = true;
        if state.warned {
            let took = now.saturating_duration_since(entry.started);
            let how = self.how;
            contained(|| entry.report.ended(entry.call, took, how));
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Runs on the thread that ends a watch right before it takes the
    /// call's lock, so a test can hold a slow report until the end waits
    /// for it.
    static BEFORE_END_LOCK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.finish(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// What a report heard, in order.
    #[derive(Debug, PartialEq)]
    enum Heard {
        Slow(&'static str, Duration, Duration, Duration),
        Ended(&'static str, Duration, Ended),
    }

    #[derive(Default)]
    struct Recording(Mutex<Vec<Heard>>);

    impl Recording {
        fn heard(&self) -> Vec<Heard> {
            std::mem::take(&mut *lock(&self.0))
        }
    }

    impl SlowCallReport for Recording {
        fn slow(
            &self,
            call: &'static str,
            slow_after: Duration,
            stop_at: Duration,
            rebuilds: Duration,
        ) {
            lock(&self.0).push(Heard::Slow(call, slow_after, stop_at, rebuilds));
        }

        fn ended(&self, call: &'static str, took: Duration, how: Ended) {
            lock(&self.0).push(Heard::Ended(call, took, how));
        }
    }

    const SLOW: Duration = Duration::from_millis(100);
    const STOP: Duration = Duration::from_secs(5);

    fn after(t0: Instant, millis: u64) -> Instant {
        t0 + Duration::from_millis(millis)
    }

    /// A watch with one call that started at the returned instant.
    fn watching() -> (Arc<SlowWatch>, Arc<Recording>, Watching, Instant) {
        let watch = Arc::new(SlowWatch::default());
        let report = Arc::new(Recording::default());
        let t0 = Instant::now();
        let call = watch.watch(
            t0,
            SLOW,
            STOP,
            Duration::ZERO,
            "search",
            Arc::clone(&report) as _,
        );
        (watch, report, call, t0)
    }

    #[test]
    fn a_call_is_not_reported_before_its_slow_time() {
        let (watch, report, call, t0) = watching();

        watch.look(after(t0, 99));
        call.end_at(after(t0, 99));

        assert_eq!(
            report.heard(),
            [],
            "a call that ends in time is never named"
        );
    }

    #[test]
    fn the_time_a_call_has_for_rebuilds_reaches_its_report() {
        let watch = Arc::new(SlowWatch::default());
        let report = Arc::new(Recording::default());
        let t0 = Instant::now();
        let rebuilds = Duration::from_secs(300);
        let call = watch.watch(t0, SLOW, STOP, rebuilds, "update", Arc::clone(&report) as _);

        watch.look(after(t0, 100));
        call.end_at(after(t0, 200));

        assert_eq!(
            report.heard()[0],
            Heard::Slow("update", SLOW, STOP, rebuilds)
        );
    }

    #[test]
    fn a_slow_call_is_reported_once_and_again_when_it_ends() {
        let (watch, report, call, t0) = watching();

        watch.look(after(t0, 100));
        watch.look(after(t0, 150));
        watch.look(after(t0, 4_000));
        call.end_at(after(t0, 4_200));

        assert_eq!(
            report.heard(),
            [
                Heard::Slow("search", SLOW, STOP, Duration::ZERO),
                Heard::Ended("search", Duration::from_millis(4_200), Ended::Returned),
            ]
        );
    }

    #[test]
    fn a_stopped_call_ends_as_stopped() {
        let (watch, report, mut call, t0) = watching();
        watch.look(after(t0, 100));

        call.stopped();
        call.end_at(after(t0, 5_000));

        assert_eq!(
            report.heard().last(),
            Some(&Heard::Ended(
                "search",
                Duration::from_millis(5_000),
                Ended::Stopped
            ))
        );
    }

    #[test]
    fn an_ended_call_leaves_the_watch_and_is_not_reported_later() {
        let (watch, report, call, t0) = watching();

        call.end_at(after(t0, 50));
        watch.look(after(t0, 500));

        assert_eq!(watch.watched(), 0);
        assert_eq!(report.heard(), []);
    }

    #[test]
    fn a_dropped_watch_ends_the_call() {
        let (watch, _report, call, _t0) = watching();

        drop(call);

        assert_eq!(watch.watched(), 0);
    }

    /// A report that is still being written when the call ends: the end
    /// waits for it, so the card never keeps a note of a call that ended.
    #[test]
    fn an_end_during_the_slow_report_is_reported_after_it() {
        struct Blocking {
            entered: Mutex<mpsc::Sender<()>>,
            release: Mutex<mpsc::Receiver<()>>,
            heard: Recording,
        }
        impl SlowCallReport for Blocking {
            fn slow(
                &self,
                call: &'static str,
                slow_after: Duration,
                stop_at: Duration,
                rebuilds: Duration,
            ) {
                lock(&self.entered).send(()).expect("the test listens");
                lock(&self.release)
                    .recv_timeout(Duration::from_secs(10))
                    .expect("the test releases the report");
                self.heard.slow(call, slow_after, stop_at, rebuilds);
            }

            fn ended(&self, call: &'static str, took: Duration, how: Ended) {
                self.heard.ended(call, took, how);
            }
        }
        let (entered, entering) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let report = Arc::new(Blocking {
            entered: Mutex::new(entered),
            release: Mutex::new(released),
            heard: Recording::default(),
        });
        let watch = Arc::new(SlowWatch::default());
        let t0 = Instant::now();
        let call = watch.watch(
            t0,
            SLOW,
            STOP,
            Duration::ZERO,
            "update",
            Arc::clone(&report) as _,
        );
        let looking = {
            let watch = Arc::clone(&watch);
            std::thread::spawn(move || watch.look(after(t0, 200)))
        };
        entering
            .recv_timeout(Duration::from_secs(10))
            .expect("the slow report runs");

        let (ending_now, about_to_end) = mpsc::channel();
        let ending = std::thread::spawn(move || {
            BEFORE_END_LOCK.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move || {
                    ending_now.send(()).expect("the test listens");
                }));
            });
            call.end_at(after(t0, 300));
        });
        // The end is about to take the call's lock, which the slow report
        // holds: only now may the report finish.
        about_to_end
            .recv_timeout(Duration::from_secs(10))
            .expect("the end comes");
        release.send(()).expect("the report waits");
        looking.join().expect("the look ends");
        ending.join().expect("the end ends");

        assert_eq!(
            report.heard.heard(),
            [
                Heard::Slow("update", SLOW, STOP, Duration::ZERO),
                Heard::Ended("update", Duration::from_millis(300), Ended::Returned),
            ]
        );
    }

    /// A report that panics on the ticker thread must leave the ticker
    /// running, and a later end must not panic in its drop.
    #[test]
    fn a_panicking_report_is_contained() {
        struct Panicking;
        impl SlowCallReport for Panicking {
            fn slow(&self, _: &'static str, _: Duration, _: Duration, _: Duration) {
                panic!("a report bug");
            }

            fn ended(&self, _: &'static str, _: Duration, _: Ended) {
                panic!("a report bug");
            }
        }
        let watch = Arc::new(SlowWatch::default());
        let t0 = Instant::now();
        let failing = watch.watch(
            t0,
            SLOW,
            STOP,
            Duration::ZERO,
            "search",
            Arc::new(Panicking),
        );
        let report = Arc::new(Recording::default());
        let other = watch.watch(
            t0,
            SLOW,
            STOP,
            Duration::ZERO,
            "update",
            Arc::clone(&report) as _,
        );

        watch.look(after(t0, 200));
        failing.end_at(after(t0, 300));
        watch.look(after(t0, 400));
        other.end_at(after(t0, 500));

        assert_eq!(
            report.heard(),
            [
                Heard::Slow("update", SLOW, STOP, Duration::ZERO),
                Heard::Ended("update", Duration::from_millis(500), Ended::Returned),
            ],
            "the other call is still reported"
        );
    }
}
