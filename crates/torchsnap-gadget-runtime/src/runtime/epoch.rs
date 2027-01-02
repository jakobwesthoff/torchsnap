// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Epoch ticker
//
// wasmtime stops a guest that runs past its epoch deadline, and the
// epoch only moves when the host increments it. One thread per
// runtime increments it, but only while a guest call runs: an idle
// launcher wakes no thread. Deadlines count epochs from the moment
// they are set, and the epoch stands still while nothing runs, so a
// deadline set for a call never expires before the call starts.
// =========================================================

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wasmtime::Store;

use super::call_clock::{CallClock, Held};
use super::limits::{CallClass, GuestLimits};
use super::slow::{SlowCallReport, SlowWatch, Watching};
use super::state::GadgetState;

// =========================================================
// The budget of one call
//
// A call has one clock (`call_clock.rs`): wall time from its start.
// The limit of its class counts everything the call does, guest
// compute, calls into the host and waits in a host import alike, so a
// call that hangs in a sleep is stopped at the same moment as one that
// spins. A wait that really takes long (a network request, a command)
// goes through the `requests` imports and does not hold the call. The
// one thing that holds the clock is a gadget's VACUUM
// (`host/sql.rs`), except in a teardown call.
// =========================================================

/// What the epoch callback does when a call reaches its deadline.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The call is out of time.
    Stop,
    /// The call has time left: the next deadline, in ticks.
    Continue(u64),
}

/// The request to end the running call, seen by everything that can hold it:
/// the epoch callback, a blocking WASI wait and a SQL statement.
#[derive(Default)]
pub(crate) struct AbortSignal {
    flag: Arc<AtomicBool>,
    wake: tokio::sync::Notify,
}

impl AbortSignal {
    /// Ends the call, and every later one.
    pub(crate) fn set(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }

    pub(crate) fn is_set(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// The same flag, for code that cannot depend on this type (the SQL
    /// progress handler).
    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    /// Resolves once the signal is set. The flag is read after the
    /// notification is registered, so a `set` in between is not missed.
    pub(crate) async fn wait(&self) {
        loop {
            let notified = self.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_set() {
                return;
            }
            notified.await;
        }
    }
}

/// How much of its time the running call has used. Every method takes the
/// time as an argument, so tests drive it with made-up instants.
pub(crate) struct CallBudget {
    tick: Duration,
    clock: Option<Arc<CallClock>>,
    limit: Duration,
    /// Set for a call whose time all counts, so that nothing may hold
    /// its clock.
    hold_forbidden: bool,
    /// Set from outside when the call must end now, so the epoch callback
    /// stops it at its next look.
    abort: Option<Arc<AbortSignal>>,
}

impl CallBudget {
    pub(crate) fn new(tick: Duration) -> Self {
        Self {
            tick,
            clock: None,
            limit: Duration::ZERO,
            hold_forbidden: false,
            abort: None,
        }
    }

    /// The flag that ends the running call at its next look. Once it has
    /// been asked for, the budget looks every tick instead of at the end of
    /// the time that is left, so an abort takes effect within one tick.
    pub(crate) fn abort_handle(&mut self) -> Arc<AbortSignal> {
        Arc::clone(self.abort.get_or_insert_with(Arc::default))
    }

    /// Whether an abort handle was handed out.
    pub(crate) fn can_abort(&self) -> bool {
        self.abort.is_some()
    }

    /// The abort flag as a plain atomic, for a statement that must read it.
    /// `None` while no abort handle was handed out.
    pub(crate) fn abort_flag(&self) -> Option<Arc<AtomicBool>> {
        self.abort.as_ref().map(|signal| signal.flag())
    }

    /// The signal that ends the call from outside, for a wait that must watch it.
    pub(crate) fn abort_signal(&self) -> Option<Arc<AbortSignal>> {
        self.abort.clone()
    }

    /// Whether the call was ended from outside.
    pub(crate) fn aborted(&self) -> bool {
        self.abort.as_ref().is_some_and(|signal| signal.is_set())
    }

    /// A call starts with `limit` of wall time, counted by the returned
    /// clock.
    pub(crate) fn start(&mut self, now: Instant, limit: Duration) -> Arc<CallClock> {
        let clock = CallClock::started(now);
        self.clock = Some(Arc::clone(&clock));
        self.limit = limit;
        self.hold_forbidden = false;
        clock
    }

    /// Makes all of the running call's time count, whatever it does. A
    /// teardown call keeps to its limit, since a turn-off and a quit wait
    /// no longer than that (ADR 109).
    pub(crate) fn forbid_hold(&mut self) {
        self.hold_forbidden = true;
    }

    /// Stops the running call's clock at `now`, until the returned value
    /// drops. `None` when its time counts whatever it does, and when no
    /// call runs.
    pub(crate) fn hold(&self, now: Instant) -> Option<Held> {
        let clock = self.clock.as_ref().filter(|_| !self.hold_forbidden)?;
        Some(clock.hold(now))
    }

    /// The call reached its epoch deadline at `now`: stop it, or say when
    /// to look again.
    pub(crate) fn verdict(&mut self, now: Instant) -> Verdict {
        let Some(clock) = self.clock.as_ref() else {
            return Verdict::Stop;
        };
        if self.aborted() {
            return Verdict::Stop;
        }
        let elapsed = clock.elapsed(now);
        if elapsed >= self.limit {
            return Verdict::Stop;
        }
        // The epoch may move right after the deadline is set, so one more
        // tick than the wait needs keeps the next look from coming early.
        let mut wait = self.limit - elapsed;
        if self.abort.is_some() {
            wait = wait.min(self.tick);
        }
        let tick = self.tick.as_nanos().max(1);
        Verdict::Continue(u64::try_from(wait.as_nanos().div_ceil(tick) + 1).unwrap_or(u64::MAX))
    }

    /// The instant the running call reaches its limit, which every wait in
    /// the host ends at. `None` before the first call; after a call ends,
    /// the deadline of that call, since host imports run only inside a call.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.clock.as_ref().map(|clock| clock.deadline(self.limit))
    }

    /// How long the running call may still take. `None` when no call runs.
    pub(crate) fn remaining(&self, now: Instant) -> Option<Duration> {
        let clock = self.clock.as_ref()?;
        Some(self.limit.saturating_sub(clock.elapsed(now)))
    }
}

/// Starts the ticker's work for a guest call, sets its deadline and
/// watches it for its slow time.
pub(crate) struct CallTiming {
    ticker: EpochTicker,
    limits: GuestLimits,
    /// The running calls, which the ticker looks at on each tick.
    watch: Arc<SlowWatch>,
}

impl CallTiming {
    pub(crate) fn new(ticker: EpochTicker, limits: GuestLimits, watch: Arc<SlowWatch>) -> Self {
        Self {
            ticker,
            limits,
            watch,
        }
    }

    pub(crate) fn limits(&self) -> &GuestLimits {
        &self.limits
    }

    /// Prepare `store` for a guest call of `class`: the epoch ticks until
    /// the returned value drops, and the call traps when it has run for
    /// the class's limit. The deadline counts from now, so it is set
    /// before every call and before instantiating: a store that is idle
    /// has no standing deadline. A call of a class that has a slow time is
    /// reported to `report` under the name `call` once it runs past it.
    pub(crate) fn begin(
        &self,
        store: &mut Store<GadgetState>,
        class: CallClass,
        call: &'static str,
        report: Arc<dyn SlowCallReport>,
    ) -> RunningCall {
        let mut running = self.ticker.call_started();
        let budget = &mut store.data_mut().budget;
        let clock = budget.start(Instant::now(), self.limits.limit(class));
        if class == CallClass::Teardown {
            budget.forbid_hold();
        }
        if let Some(slow_after) = self.limits.slow_after(class) {
            running.watching =
                Some(
                    self.watch
                        .watch(clock, slow_after, self.limits.limit(class), call, report),
                );
        }
        // A call that can be aborted is looked at after its first tick, and
        // the budget asks for the next look one tick on, so the abort flag
        // is read often. The look is cheap: it compares two instants.
        let ticks = if store.data().budget.can_abort() {
            1
        } else {
            self.limits.deadline_ticks(class)
        };
        store.set_epoch_deadline(ticks);
        running
    }

    /// [`CallTiming::begin`] for the instantiation of a component, a long
    /// call: no export of the gadget runs yet, and what runs is the
    /// component's own start.
    pub(crate) fn begin_instantiation(
        &self,
        store: &mut Store<GadgetState>,
        report: Arc<dyn SlowCallReport>,
    ) -> RunningCall {
        self.begin(store, CallClass::Long, "start", report)
    }
}

/// Which guest calls are running, and whether the ticker should stop.
#[derive(Default)]
struct ClockState {
    running_calls: usize,
    closed: bool,
}

/// Shared between the ticker thread and everything that starts calls.
struct EpochClock {
    state: Mutex<ClockState>,
    changed: Condvar,
}

impl EpochClock {
    fn lock(&self) -> MutexGuard<'_, ClockState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Owns the ticker thread. The thread ends when the last owner drops, or
/// when its tick action reports that there is nothing left to tick.
pub(crate) struct EpochTicker {
    clock: Arc<EpochClock>,
}

/// Keeps the ticker running for as long as it lives, and the call watched
/// for its slow time.
pub(crate) struct RunningCall {
    clock: Arc<EpochClock>,
    watching: Option<Watching>,
}

impl RunningCall {
    /// The host stopped the call; a slow report names it a stop.
    pub(crate) fn stopped(&mut self) {
        if let Some(watching) = &mut self.watching {
            watching.stopped();
        }
    }
}

impl EpochTicker {
    /// Start the ticker. `on_tick` runs once per `tick` while a call runs
    /// and answers whether to go on.
    pub(crate) fn start(
        tick: Duration,
        on_tick: impl FnMut() -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        // The program detaches the thread: it ends by itself when the last
        // owner drops or the tick action says it is done.
        Self::start_joinable(tick, on_tick).map(|(ticker, _thread)| ticker)
    }

    /// [`EpochTicker::start`] that also hands out the ticker's thread, for
    /// a caller that waits for it to end.
    pub(crate) fn start_joinable(
        tick: Duration,
        mut on_tick: impl FnMut() -> bool + Send + 'static,
    ) -> std::io::Result<(Self, JoinHandle<()>)> {
        let clock = Arc::new(EpochClock {
            state: Mutex::new(ClockState::default()),
            changed: Condvar::new(),
        });
        let thread_clock = Arc::clone(&clock);
        let thread = std::thread::Builder::new()
            .name("torchsnap-epoch".into())
            .spawn(move || tick_while_calls_run(&thread_clock, tick, &mut on_tick))?;
        Ok((Self { clock }, thread))
    }

    /// Mark a guest call as running. The ticker ticks until the returned
    /// value drops.
    pub(crate) fn call_started(&self) -> RunningCall {
        self.clock.lock().running_calls += 1;
        self.clock.changed.notify_all();
        RunningCall {
            clock: Arc::clone(&self.clock),
            watching: None,
        }
    }

    fn close(&self) {
        self.clock.lock().closed = true;
        self.clock.changed.notify_all();
    }
}

impl Drop for EpochTicker {
    /// Closes the ticker without waiting for it: the thread may be in the
    /// middle of a tick.
    fn drop(&mut self) {
        self.close();
    }
}

impl Drop for RunningCall {
    fn drop(&mut self) {
        // The ticker notices the empty count at its next tick.
        self.clock.lock().running_calls -= 1;
    }
}

/// The ticker thread: sleep while no call runs, tick while one does.
fn tick_while_calls_run(
    clock: &EpochClock,
    tick: Duration,
    on_tick: &mut (impl FnMut() -> bool + ?Sized),
) {
    let mut state = clock.lock();
    loop {
        // Idle: nothing to tick until a call starts.
        while state.running_calls == 0 && !state.closed {
            state = clock
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if state.closed {
            return;
        }

        // Ticking: ticks are scheduled from a base instant, so a late
        // wakeup does not push every later tick back.
        let mut next = Instant::now() + tick;
        while state.running_calls > 0 {
            let wait = next.saturating_duration_since(Instant::now());
            let (woken, _timeout) = clock
                .changed
                .wait_timeout_while(state, wait, |state| !state.closed)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state = woken;
            if state.closed {
                return;
            }
            if Instant::now() < next {
                continue;
            }
            if state.running_calls == 0 {
                break;
            }
            drop(state);
            let keep_going = on_tick();
            state = clock.lock();
            if !keep_going {
                return;
            }
            next += tick;
            // A tick that ran far behind schedule does not make up for the
            // missed ones with a burst.
            next = next.max(Instant::now());
        }
    }
}

#[cfg(test)]
#[path = "epoch_tests.rs"]
mod tests;
