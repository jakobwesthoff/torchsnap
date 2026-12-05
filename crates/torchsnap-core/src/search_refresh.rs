// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// When a gadget may refresh its search results
//
// A gadget asks for a refresh (the `rerun-query` effect) when what its
// last search answered is out of date: a lookup finished, a status
// changed. The host then runs that one gadget's search again for the
// query on screen. Two rules keep a chatty gadget from flooding the
// launcher:
//
// - one run per gadget per window of 250 ms. An ask inside the window is
//   held and runs at the window's end, once; later asks fold into it.
// - no run while the gadget answers a keystroke. The keystroke's own
//   batch is newer than the ask, so the held ask runs after the batch
//   (and the host drops it when the search it belongs to has moved on).
// =========================================================

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use crate::entry_store::SearchGeneration;
use crate::gadget_host::GadgetHost;
use crate::sinks::ResultSink;
use crate::wasm::guest_lane::RuntimeTimers;
use crate::wasm::runtime::clock::{Clock, SystemClock};
use crate::wasm::runtime::lane::Timers;

/// How long a gadget waits between two refresh runs.
pub(crate) const REFRESH_WINDOW: Duration = Duration::from_millis(250);

#[derive(Default)]
struct GadgetState {
    last_run: Option<Instant>,
    /// An ask waits for the window to end or for the keystroke search.
    held: bool,
    /// A timer will look at this gadget when the window ends.
    timer_pending: bool,
    /// How many keystroke searches of this gadget run now.
    searching: usize,
}

pub(crate) struct RefreshGate {
    clock: Arc<dyn Clock>,
    timers: Arc<dyn Timers>,
    run: Arc<dyn Fn(String) + Send + Sync>,
    gadgets: Mutex<HashMap<String, GadgetState>>,
}

/// Held while a gadget answers a keystroke.
pub(crate) struct KeystrokeSearch {
    gate: Arc<RefreshGate>,
    gadget: String,
}

impl RefreshGate {
    pub(crate) fn new(
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
        run: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            clock,
            timers,
            run,
            gadgets: Mutex::new(HashMap::new()),
        })
    }

    /// The gadget asked for a refresh.
    pub(crate) fn ask(self: &Arc<Self>, gadget: &str) {
        let step = {
            let mut gadgets = self.lock();
            let state = gadgets.entry(gadget.to_owned()).or_default();
            state.held = true;
            self.decide(state)
        };
        self.carry_out(gadget, step);
    }

    /// The gadget starts to answer a keystroke. The guard says when it is
    /// done.
    pub(crate) fn keystroke(self: &Arc<Self>, gadget: &str) -> KeystrokeSearch {
        self.lock().entry(gadget.to_owned()).or_default().searching += 1;
        KeystrokeSearch {
            gate: Arc::clone(self),
            gadget: gadget.to_owned(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, GadgetState>> {
        self.gadgets
            .lock()
            .expect("the gate's lock is never held across a panic")
    }

    /// What the held ask of a gadget does now. Runs under the lock; the
    /// caller carries the step out after it let go.
    fn decide(&self, state: &mut GadgetState) -> Step {
        if !state.held || state.searching > 0 {
            return Step::Nothing;
        }
        let now = self.clock.now();
        match state.last_run {
            Some(last) if now.saturating_duration_since(last) < REFRESH_WINDOW => {
                if state.timer_pending {
                    return Step::Nothing;
                }
                state.timer_pending = true;
                Step::Wait(REFRESH_WINDOW - now.saturating_duration_since(last))
            }
            _ => {
                state.held = false;
                state.last_run = Some(now);
                Step::Run
            }
        }
    }

    fn carry_out(self: &Arc<Self>, gadget: &str, step: Step) {
        match step {
            Step::Nothing => {}
            Step::Run => (self.run)(gadget.to_owned()),
            Step::Wait(delay) => {
                let gate = Arc::clone(self);
                let gadget = gadget.to_owned();
                self.timers
                    .after(delay, Box::new(move || gate.window_ended(&gadget)));
            }
        }
    }

    fn window_ended(self: &Arc<Self>, gadget: &str) {
        let step = {
            let mut gadgets = self.lock();
            let Some(state) = gadgets.get_mut(gadget) else {
                return;
            };
            state.timer_pending = false;
            self.decide(state)
        };
        self.carry_out(gadget, step);
    }
}

// =========================================================
// The search a refresh belongs to
// =========================================================

/// What a gadget was asked in the running search, so a refresh asks it the
/// same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Searched {
    /// The text the gadget's `search` got (the query without a routed
    /// prefix).
    pub query: String,
    /// The prefix that routed the search to this gadget alone.
    pub prefix: Option<String>,
}

/// The search of the launcher that is on screen.
#[derive(Clone)]
pub(crate) struct ActiveSearch {
    pub generation: SearchGeneration,
    pub sink: Arc<dyn ResultSink>,
    /// The gadgets whose answer to a keystroke reached the sink.
    pub searched: HashMap<String, Searched>,
}

/// The host a hub refreshes through, known once the host is shared.
type HostSlot = Arc<OnceLock<Weak<GadgetHost>>>;

/// Remembers the search on screen and decides when a gadget may refresh
/// its part of it.
pub(crate) struct RefreshHub {
    gate: Arc<RefreshGate>,
    active: Mutex<Option<ActiveSearch>>,
    host: HostSlot,
}

impl RefreshHub {
    /// The hub of a host: it refreshes through the host once `bind` told
    /// it which.
    pub(crate) fn new() -> Arc<Self> {
        let host: HostSlot = Arc::new(OnceLock::new());
        let target = Arc::clone(&host);
        let run = Arc::new(move |gadget: String| {
            let Some(host) = target.get().and_then(Weak::upgrade) else {
                return;
            };
            crate::runtime::spawn(async move { host.refresh_run(&gadget).await });
        });
        Arc::new(Self {
            gate: RefreshGate::new(Arc::new(SystemClock), Arc::new(RuntimeTimers), run),
            active: Mutex::new(None),
            host,
        })
    }

    /// The host that runs the refreshes.
    pub(crate) fn bind(&self, host: Weak<GadgetHost>) {
        crate::best_effort::discard(self.host.set(host), "a host binds its hub once");
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<ActiveSearch>> {
        self.active
            .lock()
            .expect("the hub's lock is never held across a panic")
    }

    /// A new search replaces the one on screen.
    pub(crate) fn begin(&self, generation: SearchGeneration, sink: Arc<dyn ResultSink>) {
        *self.lock() = Some(ActiveSearch {
            generation,
            sink,
            searched: HashMap::new(),
        });
    }

    /// The gadget's answer to a keystroke of the search `generation`
    /// reached the sink.
    pub(crate) fn record(
        &self,
        generation: SearchGeneration,
        gadget: &str,
        query: &str,
        prefix: Option<&str>,
    ) {
        let mut active = self.lock();
        let Some(active) = active.as_mut().filter(|a| a.generation == generation) else {
            return;
        };
        active.searched.insert(
            gadget.to_owned(),
            Searched {
                query: query.to_owned(),
                prefix: prefix.map(str::to_owned),
            },
        );
    }

    /// The search on screen and what `gadget` was asked in it.
    pub(crate) fn ticket(&self, gadget: &str) -> Option<(ActiveSearch, Searched)> {
        let active = self.lock().clone()?;
        let searched = active.searched.get(gadget)?.clone();
        Some((active, searched))
    }

    /// The search that owns `sink` is over (its handle was dropped or the
    /// sink closed).
    pub(crate) fn end(&self, sink: &Arc<dyn ResultSink>) {
        let mut active = self.lock();
        if active
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(&active.sink, sink))
        {
            *active = None;
        }
    }

    /// The gadget asked for a refresh of its part of the search.
    pub(crate) fn ask(&self, gadget: &str) {
        self.gate.ask(gadget);
    }

    pub(crate) fn keystroke(&self, gadget: &str) -> KeystrokeSearch {
        self.gate.keystroke(gadget)
    }

    /// The generation and sink of the search on screen.
    pub(crate) fn active(&self) -> Option<(SearchGeneration, Arc<dyn ResultSink>)> {
        self.lock()
            .as_ref()
            .map(|active| (active.generation, Arc::clone(&active.sink)))
    }

    /// `gadget` stopped running: its inline view leaves the search on
    /// screen. Nothing happens before a host is bound or after it is gone.
    pub(crate) fn withdraw(&self, gadget: &str) {
        if let Some(host) = self.host.get().and_then(Weak::upgrade) {
            host.withdraw_inline(gadget);
        }
    }
}

/// What the gate does after it looked at a gadget.
enum Step {
    Nothing,
    Run,
    Wait(Duration),
}

impl Drop for KeystrokeSearch {
    fn drop(&mut self) {
        let step = {
            let mut gadgets = self.gate.lock();
            let Some(state) = gadgets.get_mut(&self.gadget) else {
                return;
            };
            state.searching -= 1;
            self.gate.decide(state)
        };
        self.gate.carry_out(&self.gadget, step);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::wasm::runtime::clock::FakeClock;
    use crate::wasm::runtime::lane::TimerCancel;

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
        runs: Arc<Mutex<Vec<String>>>,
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
            self.runs.lock().expect("not poisoned").clone()
        }
    }

    #[test]
    fn the_first_ask_runs_at_once() {
        let rig = rig();

        rig.gate.ask("weather");

        assert_eq!(rig.runs(), ["weather"]);
        assert!(rig.timers.delays().is_empty());
    }

    #[test]
    fn an_ask_inside_the_window_waits_for_its_end_and_later_asks_fold_into_it() {
        let rig = rig();
        rig.gate.ask("weather");
        rig.clock.advance(Duration::from_millis(100));

        rig.gate.ask("weather");
        rig.gate.ask("weather");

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
        rig.gate.ask("weather");
        rig.clock.advance(REFRESH_WINDOW);

        rig.gate.ask("weather");

        assert_eq!(rig.runs(), ["weather", "weather"]);
    }

    #[test]
    fn gadgets_do_not_share_a_window() {
        let rig = rig();

        rig.gate.ask("weather");
        rig.gate.ask("stocks");

        assert_eq!(rig.runs(), ["weather", "stocks"]);
    }

    #[test]
    fn an_ask_while_the_gadget_answers_a_keystroke_runs_after_the_answer() {
        let rig = rig();
        let keystroke = rig.gate.keystroke("weather");

        rig.gate.ask("weather");
        assert!(rig.runs().is_empty(), "not while the keystroke search runs");

        drop(keystroke);
        assert_eq!(rig.runs(), ["weather"]);
    }

    #[test]
    fn a_held_ask_that_meets_an_open_window_after_the_keystroke_waits_for_the_window() {
        let rig = rig();
        rig.gate.ask("weather");
        rig.clock.advance(Duration::from_millis(50));
        let keystroke = rig.gate.keystroke("weather");
        rig.gate.ask("weather");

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
        rig.gate.ask("weather");
        rig.clock.advance(Duration::from_millis(100));
        rig.gate.ask("weather");
        let keystroke = rig.gate.keystroke("weather");
        rig.clock.advance(Duration::from_millis(150));

        rig.timers.fire_all();
        assert_eq!(rig.runs(), ["weather"], "the keystroke search still runs");

        drop(keystroke);
        assert_eq!(rig.runs(), ["weather", "weather"]);
    }

    #[test]
    fn a_keystroke_search_without_an_ask_runs_nothing() {
        let rig = rig();

        drop(rig.gate.keystroke("weather"));

        assert!(rig.runs().is_empty());
    }

    /// A timer that outlives its gadget's state finds nothing to run.
    #[test]
    fn a_window_that_ends_for_an_unknown_gadget_runs_nothing() {
        let rig = rig();

        rig.gate.window_ended("nobody");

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
            gadget: "nobody".to_owned(),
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

        hub.record(older, "weather", "paris", None);
        assert!(hub.ticket("weather").is_none());

        hub.record(newer, "weather", "paris", Some("w"));
        let (_, searched) = hub.ticket("weather").expect("the current search counts");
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

        hub.record(generation, "weather", "paris", None);

        assert!(hub.ticket("weather").is_none());
    }

    /// A gadget's refresh that has no host to run through, because none
    /// was bound or it is gone, uses up its window and runs nothing.
    #[test]
    fn a_refresh_without_a_live_host_is_dropped() {
        let unbound = RefreshHub::new();
        unbound.ask("weather");
        let gone = RefreshHub::new();
        gone.bind(Weak::new());
        gone.ask("weather");

        for hub in [&unbound, &gone] {
            let gadgets = hub.gate.lock();
            let state = &gadgets["weather"];
            assert!(state.last_run.is_some(), "the ask took its run");
            assert!(!state.held, "the ask is not held for later");
        }
    }
}
