// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Mutex;
use torchsnap_gadget_manifest::test_support::gid;

use super::*;
use torchsnap_gadget_runtime::runtime::clock::FakeClock;
use torchsnap_gadget_runtime::runtime::lane::TimerCancel;

fn rows_of(id: &str) -> ResultSource {
    ResultSource::Gadget { id: gid(id) }
}

type TimerJob = Box<dyn FnOnce() + Send>;

/// Timers the test fires by hand.
#[derive(Default)]
struct ManualTimers {
    jobs: Mutex<Vec<(Duration, TimerJob)>>,
}

impl Timers for ManualTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        self.jobs.lock().expect("not poisoned").push((delay, job));
        TimerCancel::none()
    }
}

impl ManualTimers {
    fn delays(&self) -> Vec<Duration> {
        self.jobs
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(delay, _)| *delay)
            .collect()
    }

    fn fire_all(&self) {
        let jobs: Vec<_> = self.jobs.lock().expect("not poisoned").drain(..).collect();
        for (_, job) in jobs {
            job();
        }
    }
}

struct Rig {
    gate: Arc<RefreshGate>,
    clock: Arc<FakeClock>,
    timers: Arc<ManualTimers>,
    runs: Arc<Mutex<Vec<ResultSource>>>,
}

fn rig() -> Rig {
    let clock = FakeClock::new();
    let timers = Arc::new(ManualTimers::default());
    let runs = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&runs);
    let gate = RefreshGate::new(
        clock.clone(),
        timers.clone(),
        Arc::new(move |source| recorded.lock().expect("not poisoned").push(source)),
    );
    Rig {
        gate,
        clock,
        timers,
        runs,
    }
}

impl Rig {
    fn runs(&self) -> Vec<String> {
        self.runs
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|source| match source {
                ResultSource::Gadget { id } => id.to_string(),
                ResultSource::Catalog => "catalogs".to_owned(),
            })
            .collect()
    }
}

#[test]
fn the_first_ask_runs_at_once() {
    let rig = rig();

    rig.gate.ask(&rows_of("weather"));

    assert_eq!(rig.runs(), ["weather"]);
    assert!(rig.timers.delays().is_empty());
}

#[test]
fn an_ask_inside_the_window_waits_for_its_end_and_later_asks_fold_into_it() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(100));

    rig.gate.ask(&rows_of("weather"));
    rig.gate.ask(&rows_of("weather"));

    assert_eq!(rig.runs(), ["weather"], "nothing runs inside the window");
    assert_eq!(
        rig.timers.delays(),
        [Duration::from_millis(150)],
        "one timer, for what is left of the window"
    );

    rig.clock.advance(Duration::from_millis(150));
    rig.timers.fire_all();

    assert_eq!(rig.runs(), ["weather", "weather"], "the two asks ran once");
}

#[test]
fn an_ask_after_the_window_runs_at_once() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(REFRESH_WINDOW);

    rig.gate.ask(&rows_of("weather"));

    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn gadgets_do_not_share_a_window() {
    let rig = rig();

    rig.gate.ask(&rows_of("weather"));
    rig.gate.ask(&rows_of("stocks"));

    assert_eq!(rig.runs(), ["weather", "stocks"]);
}

#[test]
fn an_ask_while_the_gadget_answers_a_keystroke_runs_after_the_answer() {
    let rig = rig();
    let keystroke = rig.gate.keystroke(&rows_of("weather"));

    rig.gate.ask(&rows_of("weather"));
    assert!(rig.runs().is_empty(), "not while the keystroke search runs");

    drop(keystroke);
    assert_eq!(rig.runs(), ["weather"]);
}

#[test]
fn a_held_ask_that_meets_an_open_window_after_the_keystroke_waits_for_the_window() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(50));
    let keystroke = rig.gate.keystroke(&rows_of("weather"));
    rig.gate.ask(&rows_of("weather"));

    drop(keystroke);

    assert_eq!(rig.runs(), ["weather"]);
    assert_eq!(rig.timers.delays(), [Duration::from_millis(200)]);
    rig.clock.advance(Duration::from_millis(200));
    rig.timers.fire_all();
    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn a_window_that_ends_during_a_keystroke_search_waits_for_the_search() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(100));
    rig.gate.ask(&rows_of("weather"));
    let keystroke = rig.gate.keystroke(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(150));

    rig.timers.fire_all();
    assert_eq!(rig.runs(), ["weather"], "the keystroke search still runs");

    drop(keystroke);
    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn a_keystroke_search_without_an_ask_runs_nothing() {
    let rig = rig();

    drop(rig.gate.keystroke(&rows_of("weather")));

    assert!(rig.runs().is_empty());
}

/// A timer that outlives its gadget's state finds nothing to run.
#[test]
fn a_window_that_ends_for_an_unknown_gadget_runs_nothing() {
    let rig = rig();

    rig.gate.window_ended(&rows_of("nobody"));

    assert!(rig.runs().is_empty());
    assert!(rig.timers.delays().is_empty());
    assert!(rig.gate.lock().is_empty(), "no state was made for it");
}

/// The guard of a gadget without state ends without a run and without
/// counting a search down below zero.
#[test]
fn a_keystroke_guard_of_an_unknown_gadget_ends_quietly() {
    let rig = rig();

    drop(KeystrokeSearch {
        gate: Arc::clone(&rig.gate),
        source: rows_of("nobody"),
    });

    assert!(rig.runs().is_empty());
    assert!(rig.gate.lock().is_empty(), "no state was made for it");
}

fn a_sink() -> Arc<dyn ResultSink> {
    Arc::new(|_message| Ok(()))
}

/// What the answer of an older search says about a gadget is no part
/// of the search on screen.
#[test]
fn an_answer_of_another_search_is_not_recorded() {
    let hub = RefreshHub::new();
    let store = crate::entry_store::EntryStore::new();
    let older = store.begin_search();
    let newer = store.begin_search();
    hub.begin(newer, a_sink());

    hub.record(older, &rows_of("weather"), "paris", None);
    assert!(hub.ticket(&rows_of("weather")).is_none());

    hub.record(newer, &rows_of("weather"), "paris", Some("w"));
    let (_, searched) = hub
        .ticket(&rows_of("weather"))
        .expect("the current search counts");
    assert_eq!(
        searched,
        Searched {
            query: "paris".to_owned(),
            prefix: Some("w".to_owned()),
        }
    );
}

/// Without a search on screen, an answer has nothing to belong to.
#[test]
fn an_answer_without_a_search_on_screen_is_not_recorded() {
    let hub = RefreshHub::new();
    let generation = crate::entry_store::EntryStore::new().begin_search();

    hub.record(generation, &rows_of("weather"), "paris", None);

    assert!(hub.ticket(&rows_of("weather")).is_none());
}

/// A gadget's refresh that has no host to run through, because none
/// was bound or it is gone, uses up its window and runs nothing.
#[test]
fn a_refresh_without_a_live_host_is_dropped() {
    let unbound = RefreshHub::new();
    unbound.ask(&rows_of("weather"));
    let gone = RefreshHub::new();
    gone.bind(Weak::new());
    gone.ask(&rows_of("weather"));

    for hub in [&unbound, &gone] {
        let sources = hub.gate.lock();
        let state = &sources[&rows_of("weather")];
        assert!(state.last_run.is_some(), "the ask took its run");
        assert!(!state.held, "the ask is not held for later");
    }
}
