// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// When a source of rows may be asked again
//
// The rows of a search come from sources: each gadget that answers, and
// the catalogs of all gadgets as one. A source is out of date when a
// gadget asks for a refresh (the `rerun-query` effect), because a lookup
// finished or a status changed, or when a gadget publishes a new catalog.
// The host then asks that one source again for the query on screen. Two
// rules keep a chatty gadget from flooding the launcher:
//
// - one run per source per window of 250 ms. An ask inside the window is
//   held and runs at the window's end, once; later asks fold into it.
// - no run while the source answers a keystroke. The keystroke's own
//   batch is newer than the ask, so the held ask runs after the batch
//   (and the host drops it when the search it belongs to has moved on).
// =========================================================

use crate::search::RowOrder;
use crate::search::run::{call_in_search, sends_a_batch};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use torchsnap_gadget_services::host_api::commands::types::SearchMessage;

use crate::GadgetHost;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_runtime::RuntimeTimers;
use torchsnap_gadget_runtime::runtime::clock::{Clock, SystemClock};
use torchsnap_gadget_runtime::runtime::lane::Timers;
use torchsnap_gadget_services::host_api::commands::types::ResultSource;
use torchsnap_gadget_services::host_api::search_order::SearchGeneration;
use torchsnap_gadget_services::host_api::sinks::ResultSink;

/// How long a source waits between two refresh runs.
pub(crate) const REFRESH_WINDOW: Duration = Duration::from_millis(250);

#[derive(Default)]
struct SourceState {
    last_run: Option<Instant>,
    /// An ask waits for the window to end or for the keystroke search.
    held: bool,
    /// A timer will look at this source when the window ends.
    timer_pending: bool,
    /// How many keystroke searches of this source run now.
    searching: usize,
}

pub(crate) struct RefreshGate {
    clock: Arc<dyn Clock>,
    timers: Arc<dyn Timers>,
    run: Arc<dyn Fn(ResultSource) + Send + Sync>,
    sources: Mutex<HashMap<ResultSource, SourceState>>,
}

/// Held while a source answers a keystroke.
pub(crate) struct KeystrokeSearch {
    gate: Arc<RefreshGate>,
    source: ResultSource,
}

impl RefreshGate {
    pub(crate) fn new(
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
        run: Arc<dyn Fn(ResultSource) + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            clock,
            timers,
            run,
            sources: Mutex::new(HashMap::new()),
        })
    }

    /// What `source` answered is out of date.
    pub(crate) fn ask(self: &Arc<Self>, source: &ResultSource) {
        let decision = {
            let mut sources = self.lock();
            let state = sources.entry(source.clone()).or_default();
            state.held = true;
            self.decide(state)
        };
        self.carry_out(source, decision);
    }

    /// The source starts to answer a keystroke. The guard says when it is
    /// done.
    pub(crate) fn keystroke(self: &Arc<Self>, source: &ResultSource) -> KeystrokeSearch {
        self.lock().entry(source.clone()).or_default().searching += 1;
        KeystrokeSearch {
            gate: Arc::clone(self),
            source: source.clone(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<ResultSource, SourceState>> {
        self.sources
            .lock()
            .expect("the gate's lock is never held across a panic")
    }

    /// What the held ask of a source does now. Runs under the lock; the
    /// caller carries the decision out after it let go.
    fn decide(&self, state: &mut SourceState) -> GateDecision {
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

    fn carry_out(self: &Arc<Self>, source: &ResultSource, decision: GateDecision) {
        match decision {
            GateDecision::Nothing => {}
            GateDecision::Run => (self.run)(source.clone()),
            GateDecision::Wait(delay) => {
                let gate = Arc::clone(self);
                let source = source.clone();
                self.timers
                    .after(delay, Box::new(move || gate.window_ended(&source)));
            }
        }
    }

    fn window_ended(self: &Arc<Self>, source: &ResultSource) {
        let decision = {
            let mut sources = self.lock();
            let Some(state) = sources.get_mut(source) else {
                return;
            };
            state.timer_pending = false;
            self.decide(state)
        };
        self.carry_out(source, decision);
    }
}

// =========================================================
// The search a refresh belongs to
// =========================================================

/// What a source was asked in the running search, so a refresh asks it the
/// same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Searched {
    /// The text the source matched or the gadget's `search` got (the query
    /// without a routed prefix).
    pub query: String,
    /// The prefix that routed the search to this gadget alone.
    pub prefix: Option<String>,
}

/// The search of the launcher that is on screen.
#[derive(Clone)]
pub(crate) struct ActiveSearch {
    pub generation: SearchGeneration,
    pub sink: Arc<dyn ResultSink>,
    /// The sources whose answer to a keystroke reached the sink.
    pub searched: HashMap<ResultSource, Searched>,
}

/// The host a hub refreshes through, known once the host is shared.
type HostSlot = Arc<OnceLock<Weak<GadgetHost>>>;

/// Remembers the search on screen and decides when a source may refresh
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
        let run = Arc::new(move |source: ResultSource| {
            let Some(host) = target.get().and_then(Weak::upgrade) else {
                return;
            };
            torchsnap_base::runtime::spawn(async move { host.refresh_run(&source).await });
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

    /// The source's answer to a keystroke of the search `generation`
    /// reached the sink.
    pub(crate) fn record(
        &self,
        generation: SearchGeneration,
        source: &ResultSource,
        query: &str,
        prefix: Option<&str>,
    ) {
        let mut active = self.lock();
        let Some(active) = active.as_mut().filter(|a| a.generation == generation) else {
            return;
        };
        active.searched.insert(
            source.clone(),
            Searched {
                query: query.to_owned(),
                prefix: prefix.map(str::to_owned),
            },
        );
    }

    /// The search on screen and what `source` was asked in it.
    pub(crate) fn ticket(&self, source: &ResultSource) -> Option<(ActiveSearch, Searched)> {
        let active = self.lock().clone()?;
        let searched = active.searched.get(source)?.clone();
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

    /// The part `source` has of the search on screen is out of date.
    pub(crate) fn ask(&self, source: &ResultSource) {
        self.gate.ask(source);
    }

    pub(crate) fn keystroke(&self, source: &ResultSource) -> KeystrokeSearch {
        self.gate.keystroke(source)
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
            let mut sources = self.gate.lock();
            let Some(state) = sources.get_mut(&self.source) else {
                return;
            };
            state.searching -= 1;
            self.gate.decide(state)
        };
        self.gate.carry_out(&self.source, decision);
    }
}

impl GadgetHost {
    /// Asks `source` again for the search on screen and sends the answer
    /// as `Refreshed`. Dropped when the source was not asked in that
    /// search, its gadget is off, or the search has moved on.
    pub(crate) async fn refresh_run(&self, source: &ResultSource) {
        match source {
            ResultSource::Gadget { id } => self.refresh_gadget(id).await,
            ResultSource::Catalog => self.refresh_catalogs().await,
        }
    }

    /// The catalogs of all gadgets again, as one batch.
    async fn refresh_catalogs(&self) {
        // No record when the search on screen matched no catalog: a
        // gadget publishes whenever its list changes, mostly with the
        // launcher closed.
        let Some((search, searched)) = self.refresh.ticket(&ResultSource::Catalog) else {
            return;
        };
        let generation = search.generation;
        if !self.entry_store.is_current(generation) {
            return;
        }
        let entries = Arc::new(self.match_catalogs(&searched.query).await);

        // The match took its time: the user may have typed on.
        if !self.entry_store.is_current(generation) {
            return;
        }
        self.entry_store
            .insert(generation, ResultSource::Catalog, Arc::clone(&entries));
        if search
            .sink
            .send(SearchMessage::Refreshed {
                source: ResultSource::Catalog,
                entries,
            })
            .is_err()
        {
            self.refresh.end(&search.sink);
        }
    }

    /// Runs the search of `gadget_id` again.
    async fn refresh_gadget(&self, gadget_id: &GadgetId) {
        let source = ResultSource::Gadget {
            id: gadget_id.clone(),
        };
        let Some((search, searched)) = self.refresh.ticket(&source) else {
            torchsnap_base::record!(
                self.console.for_gadget(gadget_id.as_str()),
                Debug,
                "gadget.search";
                "Dropped a refresh of the gadget: the search on screen did not ask it"
            );
            return;
        };
        let generation = search.generation;
        if !self.entry_store.is_current(generation) {
            return;
        }
        let Some(gadget) = self
            .active_slot(gadget_id)
            .map(|slot| Arc::clone(&slot.gadget))
        else {
            return;
        };

        let row_order = if searched.prefix.is_some() {
            RowOrder::OfTheGadget
        } else {
            RowOrder::Merged
        };
        let Searched { query, prefix } = searched;
        let order = self.search_order(generation);
        let console = self.console.clone();
        let asked = gadget_id.clone();
        let response = torchsnap_base::runtime::spawn_blocking(move || {
            call_in_search(&console, &asked, "search", || {
                gadget.search(&query, prefix.as_deref(), order)
            })
        })
        .await
        .expect("the refresh task catches a panic in the gadget's call")
        .flatten();

        // The gadget took its time: the user may have typed on.
        if !self.entry_store.is_current(generation) {
            return;
        }
        let Some(mut response) = response else {
            return;
        };
        let inline = response.inline.take();
        let mut closed = false;

        if sends_a_batch(&response) {
            let entries = self.ranked_rows(generation, gadget_id, response, row_order);
            closed |= search
                .sink
                .send(SearchMessage::Refreshed { source, entries })
                .is_err();
        }
        closed |= self.update_inline(generation, gadget_id, inline, true, search.sink.as_ref());
        if closed {
            self.refresh.end(&search.sink);
        }
    }
}

#[cfg(test)]
#[path = "refresh_tests.rs"]
mod tests;
