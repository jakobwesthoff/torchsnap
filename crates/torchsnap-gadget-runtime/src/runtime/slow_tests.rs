// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::sync::mpsc;

/// What a report heard, in order.
#[derive(Debug, PartialEq)]
enum Heard {
    Slow(&'static str, Duration, Duration),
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
    fn slow(&self, call: &'static str, slow_after: Duration, stop_at: Duration) {
        lock(&self.0).push(Heard::Slow(call, slow_after, stop_at));
    }

    fn ended(&self, call: &'static str, took: Duration, how: Ended) {
        lock(&self.0).push(Heard::Ended(call, took, how));
    }
}

const SLOW_THRESHOLD: Duration = Duration::from_millis(100);
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

fn after(t0: Instant, millis: u64) -> Instant {
    t0 + Duration::from_millis(millis)
}

/// A watch with one call that started at the returned instant.
fn watching() -> (Arc<SlowWatch>, Arc<Recording>, Watching, Instant) {
    let watch = Arc::new(SlowWatch::default());
    let report = Arc::new(Recording::default());
    let t0 = Instant::now();
    let call = watch.watch(
        CallClock::started(t0),
        SLOW_THRESHOLD,
        STOP_TIMEOUT,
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
fn a_slow_call_is_reported_once_and_again_when_it_ends() {
    let (watch, report, call, t0) = watching();

    watch.look(after(t0, 100));
    watch.look(after(t0, 150));
    watch.look(after(t0, 4_000));
    call.end_at(after(t0, 4_200));

    assert_eq!(
        report.heard(),
        [
            Heard::Slow("search", SLOW_THRESHOLD, STOP_TIMEOUT),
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
        fn slow(&self, call: &'static str, slow_after: Duration, stop_at: Duration) {
            lock(&self.entered).send(()).expect("the test listens");
            lock(&self.release)
                .recv_timeout(Duration::from_secs(10))
                .expect("the test releases the report");
            self.heard.slow(call, slow_after, stop_at);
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
        CallClock::started(t0),
        SLOW_THRESHOLD,
        STOP_TIMEOUT,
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
        call.end_at_between(after(t0, 300), move || {
            ending_now.send(()).expect("the test listens");
        });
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
            Heard::Slow("update", SLOW_THRESHOLD, STOP_TIMEOUT),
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
        fn slow(&self, _: &'static str, _: Duration, _: Duration) {
            panic!("a report bug");
        }

        fn ended(&self, _: &'static str, _: Duration, _: Ended) {
            panic!("a report bug");
        }
    }
    let watch = Arc::new(SlowWatch::default());
    let t0 = Instant::now();
    let failing = watch.watch(
        CallClock::started(t0),
        SLOW_THRESHOLD,
        STOP_TIMEOUT,
        "search",
        Arc::new(Panicking),
    );
    let report = Arc::new(Recording::default());
    let other = watch.watch(
        CallClock::started(t0),
        SLOW_THRESHOLD,
        STOP_TIMEOUT,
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
            Heard::Slow("update", SLOW_THRESHOLD, STOP_TIMEOUT),
            Heard::Ended("update", Duration::from_millis(500), Ended::Returned),
        ],
        "the other call is still reported"
    );
}

#[test]
fn time_that_held_the_clock_makes_no_call_slow() {
    let watch = Arc::new(SlowWatch::default());
    let report = Arc::new(Recording::default());
    let t0 = Instant::now();
    let clock = CallClock::started(t0);
    let call = watch.watch(
        Arc::clone(&clock),
        SLOW_THRESHOLD,
        STOP_TIMEOUT,
        "update",
        Arc::clone(&report) as _,
    );

    let held = clock.hold(after(t0, 50));
    watch.look(after(t0, 10_000));
    assert_eq!(report.heard(), [], "held, however late the look");
    held.end_at(after(t0, 10_000));
    watch.look(after(t0, 10_049));
    assert_eq!(report.heard(), [], "99 ms of the call count so far");
    watch.look(after(t0, 10_050));
    call.end_at(after(t0, 10_200));

    assert_eq!(
        report.heard(),
        [
            Heard::Slow("update", SLOW_THRESHOLD, STOP_TIMEOUT),
            Heard::Ended("update", Duration::from_millis(250), Ended::Returned),
        ]
    );
}
