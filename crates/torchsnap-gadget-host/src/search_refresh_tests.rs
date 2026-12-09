// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Mutex;
use torchsnap_gadget_manifest::test_support::gid;

use super::*;
use torchsnap_gadget_runtime::runtime::clock::FakeClock;
use torchsnap_gadget_runtime::runtime::lane::TimerCancel;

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
    runs: Arc<Mutex<Vec<GadgetId>>>,
}

fn rig() -> Rig {
    let clock = FakeClock::new();
    let timers = Arc::new(ManualTimers::default());
    let runs = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&runs);
    let gate = RefreshGate::new(
        clock.clone(),
        timers.clone(),
        Arc::new(move |gadget| recorded.lock().expect("not poisoned").push(gadget)),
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
            .map(GadgetId::to_string)
            .collect()
    }
}

#[test]
fn the_first_ask_runs_at_once() {
    let rig = rig();

    rig.gate.ask(&gid("weather"));

    assert_eq!(rig.runs(), ["weather"]);
    assert!(rig.timers.delays().is_empty());
}

#[test]
fn an_ask_inside_the_window_waits_for_its_end_and_later_asks_fold_into_it() {
    let rig = rig();
    rig.gate.ask(&gid("weather"));
    rig.clock.advance(Duration::from_millis(100));

    rig.gate.ask(&gid("weather"));
    rig.gate.ask(&gid("weather"));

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
    rig.gate.ask(&gid("weather"));
    rig.clock.advance(REFRESH_WINDOW);

    rig.gate.ask(&gid("weather"));

    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn gadgets_do_not_share_a_window() {
    let rig = rig();

    rig.gate.ask(&gid("weather"));
    rig.gate.ask(&gid("stocks"));

    assert_eq!(rig.runs(), ["weather", "stocks"]);
}

#[test]
fn an_ask_while_the_gadget_answers_a_keystroke_runs_after_the_answer() {
    let rig = rig();
    let keystroke = rig.gate.keystroke(&gid("weather"));

    rig.gate.ask(&gid("weather"));
    assert!(rig.runs().is_empty(), "not while the keystroke search runs");

    drop(keystroke);
    assert_eq!(rig.runs(), ["weather"]);
}

#[test]
fn a_held_ask_that_meets_an_open_window_after_the_keystroke_waits_for_the_window() {
    let rig = rig();
    rig.gate.ask(&gid("weather"));
    rig.clock.advance(Duration::from_millis(50));
    let keystroke = rig.gate.keystroke(&gid("weather"));
    rig.gate.ask(&gid("weather"));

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
    rig.gate.ask(&gid("weather"));
    rig.clock.advance(Duration::from_millis(100));
    rig.gate.ask(&gid("weather"));
    let keystroke = rig.gate.keystroke(&gid("weather"));
    rig.clock.advance(Duration::from_millis(150));

    rig.timers.fire_all();
    assert_eq!(rig.runs(), ["weather"], "the keystroke search still runs");

    drop(keystroke);
    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn a_keystroke_search_without_an_ask_runs_nothing() {
    let rig = rig();

    drop(rig.gate.keystroke(&gid("weather")));

    assert!(rig.runs().is_empty());
}

/// A timer that outlives its gadget's state finds nothing to run.
#[test]
fn a_window_that_ends_for_an_unknown_gadget_runs_nothing() {
    let rig = rig();

    rig.gate.window_ended(&gid("nobody"));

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
        gadget: gid("nobody"),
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
    let store = torchsnap_gadget_services::host_api::entry_store::EntryStore::new();
    let older = store.begin_search();
    let newer = store.begin_search();
    hub.begin(newer, a_sink());

    hub.record(older, &gid("weather"), "paris", None);
    assert!(hub.ticket(&gid("weather")).is_none());

    hub.record(newer, &gid("weather"), "paris", Some("w"));
    let (_, searched) = hub
        .ticket(&gid("weather"))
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
    let generation =
        torchsnap_gadget_services::host_api::entry_store::EntryStore::new().begin_search();

    hub.record(generation, &gid("weather"), "paris", None);

    assert!(hub.ticket(&gid("weather")).is_none());
}

/// A gadget's refresh that has no host to run through, because none
/// was bound or it is gone, uses up its window and runs nothing.
#[test]
fn a_refresh_without_a_live_host_is_dropped() {
    let unbound = RefreshHub::new();
    unbound.ask(&gid("weather"));
    let gone = RefreshHub::new();
    gone.bind(Weak::new());
    gone.ask(&gid("weather"));

    for hub in [&unbound, &gone] {
        let gadgets = hub.gate.lock();
        let state = &gadgets["weather"];
        assert!(state.last_run.is_some(), "the ask took its run");
        assert!(!state.held, "the ask is not held for later");
    }
}
