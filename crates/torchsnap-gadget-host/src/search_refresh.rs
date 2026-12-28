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

use super::GadgetHost;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_runtime::RuntimeTimers;
use torchsnap_gadget_runtime::runtime::clock::{Clock, SystemClock};
use torchsnap_gadget_runtime::runtime::lane::Timers;
use torchsnap_gadget_services::host_api::search_order::SearchGeneration;
use torchsnap_gadget_services::host_api::sinks::ResultSink;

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
    run: Arc<dyn Fn(GadgetId) + Send + Sync>,
    gadgets: Mutex<HashMap<GadgetId, GadgetState>>,
}

/// Held while a gadget answers a keystroke.
pub(crate) struct KeystrokeSearch {
    gate: Arc<RefreshGate>,
    gadget: GadgetId,
}

impl RefreshGate {
    pub(crate) fn new(
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
        run: Arc<dyn Fn(GadgetId) + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            clock,
            timers,
            run,
            gadgets: Mutex::new(HashMap::new()),
        })
    }

    /// The gadget asked for a refresh.
    pub(crate) fn ask(self: &Arc<Self>, gadget: &GadgetId) {
        let decision = {
            let mut gadgets = self.lock();
            let state = gadgets.entry(gadget.clone()).or_default();
            state.held = true;
            self.decide(state)
        };
        self.carry_out(gadget, decision);
    }

    /// The gadget starts to answer a keystroke. The guard says when it is
    /// done.
    pub(crate) fn keystroke(self: &Arc<Self>, gadget: &GadgetId) -> KeystrokeSearch {
        self.lock().entry(gadget.clone()).or_default().searching += 1;
        KeystrokeSearch {
            gate: Arc::clone(self),
            gadget: gadget.clone(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<GadgetId, GadgetState>> {
        self.gadgets
            .lock()
            .expect("the gate's lock is never held across a panic")
    }

    /// What the held ask of a gadget does now. Runs under the lock; the
    /// caller carries the decision out after it let go.
    fn decide(&self, state: &mut GadgetState) -> GateDecision {
        if !state.held || state.searching > 0 {
            return GateDecision::Nothing;
        }
        let now = self.clock.now();
        match state.last_run {
            Some(last) if now.saturating_duration_since(last) < REFRESH_WINDOW => {
                if state.timer_pending {
                    return GateDecision::Nothing;
                }
                state.timer_pending = true;
                GateDecision::Wait(REFRESH_WINDOW - now.saturating_duration_since(last))
            }
            _ => {
                state.held = false;
                state.last_run = Some(now);
                GateDecision::Run
            }
        }
    }

    fn carry_out(self: &Arc<Self>, gadget: &GadgetId, decision: GateDecision) {
        match decision {
            GateDecision::Nothing => {}
            GateDecision::Run => (self.run)(gadget.clone()),
            GateDecision::Wait(delay) => {
                let gate = Arc::clone(self);
                let gadget = gadget.clone();
                self.timers
                    .after(delay, Box::new(move || gate.window_ended(&gadget)));
            }
        }
    }

    fn window_ended(self: &Arc<Self>, gadget: &GadgetId) {
        let decision = {
            let mut gadgets = self.lock();
            let Some(state) = gadgets.get_mut(gadget) else {
                return;
            };
            state.timer_pending = false;
            self.decide(state)
        };
        self.carry_out(gadget, decision);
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
    pub searched: HashMap<GadgetId, Searched>,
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
        let run = Arc::new(move |gadget: GadgetId| {
            let Some(host) = target.get().and_then(Weak::upgrade) else {
                return;
            };
            torchsnap_base::runtime::spawn(async move { host.refresh_run(&gadget).await });
        });
        Arc::new(Self {
            gate: RefreshGate::new(Arc::new(SystemClock), Arc::new(RuntimeTimers), run),
            active: Mutex::new(None),
            host,
        })
    }

    /// The host that runs the refreshes.
    pub(crate) fn bind(&self, host: Weak<GadgetHost>) {
        torchsnap_base::best_effort::discard(self.host.set(host), "a host binds its hub once");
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
        gadget: &GadgetId,
        query: &str,
        prefix: Option<&str>,
    ) {
        let mut active = self.lock();
        let Some(active) = active.as_mut().filter(|a| a.generation == generation) else {
            return;
        };
        active.searched.insert(
            gadget.clone(),
            Searched {
                query: query.to_owned(),
                prefix: prefix.map(str::to_owned),
            },
        );
    }

    /// The search on screen and what `gadget` was asked in it.
    pub(crate) fn ticket(&self, gadget: &GadgetId) -> Option<(ActiveSearch, Searched)> {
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
    pub(crate) fn ask(&self, gadget: &GadgetId) {
        self.gate.ask(gadget);
    }

    pub(crate) fn keystroke(&self, gadget: &GadgetId) -> KeystrokeSearch {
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
    pub(crate) fn withdraw(&self, gadget: &GadgetId) {
        if let Some(host) = self.host.get().and_then(Weak::upgrade) {
            host.withdraw_inline(gadget);
        }
    }
}

/// What the gate does after it looked at a gadget.
enum GateDecision {
    Nothing,
    Run,
    Wait(Duration),
}

impl Drop for KeystrokeSearch {
    fn drop(&mut self) {
        let decision = {
            let mut gadgets = self.gate.lock();
            let Some(state) = gadgets.get_mut(&self.gadget) else {
                return;
            };
            state.searching -= 1;
            self.gate.decide(state)
        };
        self.gate.carry_out(&self.gadget, decision);
    }
}

#[cfg(test)]
#[path = "search_refresh_tests.rs"]
mod tests;
