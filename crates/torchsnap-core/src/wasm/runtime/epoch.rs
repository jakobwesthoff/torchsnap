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
#[cfg(test)]
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wasmtime::Store;

use super::limits::{CallClass, GuestLimits};
use super::slow::{SlowCallReport, SlowWatch, Watching};
use super::state::GadgetState;

// =========================================================
// The budget of one call
//
// The time limit counts guest compute. A call that waits in a
// host import (a WASI poll, an opener call waiting for open(1))
// is not computing, so the import credits that wait with
// a `HostWait` guard. The time is not charged against the limit,
// but it is charged against a ceiling of limit plus a fixed
// allowance, or a guest that calls the host in a loop would never
// be stopped. Every other host call counts as guest time: a copy
// of a large argument, and a SQL statement, which runs on the
// host's CPU for the guest.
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

/// The time the running call spent waiting in host imports.
#[derive(Default)]
struct HostWaits {
    time: Duration,
    depth: u32,
    entered: Option<Instant>,
}

/// How much of its time the running call has used. Every method takes the
/// time as an argument, so tests drive it with made-up instants.
pub(crate) struct CallBudget {
    tick: Duration,
    started: Option<Instant>,
    limit: Duration,
    ceiling: Duration,
    /// Shared with the `HostWait` guards, which outlive the borrow of the
    /// budget that an import holds.
    waits: Arc<Mutex<HostWaits>>,
    stopped_at_ceiling: bool,
    /// Set from outside when the call must end now, so the epoch callback
    /// stops it at its next look.
    abort: Option<Arc<AbortSignal>>,
    /// What the running call may spend on FTS5 rebuilds in all.
    rebuild_total: Duration,
    /// What is left of it.
    rebuild_left: Duration,
    /// What the call's rebuilds spent, which counts neither as guest time
    /// nor against the ceiling.
    rebuild_credit: Duration,
    rebuild_ran_out: bool,
}

impl CallBudget {
    pub(crate) fn new(tick: Duration) -> Self {
        Self {
            tick,
            started: None,
            limit: Duration::ZERO,
            ceiling: Duration::ZERO,
            waits: Arc::default(),
            stopped_at_ceiling: false,
            abort: None,
            rebuild_total: Duration::ZERO,
            rebuild_left: Duration::ZERO,
            rebuild_credit: Duration::ZERO,
            rebuild_ran_out: false,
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

    fn waits(&self) -> MutexGuard<'_, HostWaits> {
        self.waits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A call starts with `limit` of guest time and `allowance` more for
    /// time in the host.
    pub(crate) fn start(&mut self, now: Instant, limit: Duration, allowance: Duration) {
        self.started = Some(now);
        self.limit = limit;
        self.ceiling = limit + allowance;
        *self.waits() = HostWaits::default();
        self.stopped_at_ceiling = false;
        self.rebuild_total = Duration::ZERO;
        self.rebuild_left = Duration::ZERO;
        self.rebuild_credit = Duration::ZERO;
        self.rebuild_ran_out = false;
    }

    /// The import that calls this waits for something outside the guest
    /// until the returned guard drops. The wait does not count against the
    /// guest's time limit.
    pub(crate) fn host_wait(&self) -> HostWait {
        let waits = Arc::clone(&self.waits);
        enter_wait(
            &mut waits
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            Instant::now(),
        );
        HostWait { waits }
    }

    /// A wait in the host begins.
    #[cfg(test)]
    pub(crate) fn entering_host(&mut self, now: Instant) {
        enter_wait(&mut self.waits(), now);
    }

    /// The wait in the host ends.
    #[cfg(test)]
    pub(crate) fn returned_from_host(&mut self, now: Instant) {
        leave_wait(&mut self.waits(), now);
    }

    /// The call reached its epoch deadline at `now`: stop it, or say when
    /// to look again.
    pub(crate) fn verdict(&mut self, now: Instant) -> Verdict {
        let Some(started) = self.started else {
            return Verdict::Stop;
        };
        if self.aborted() {
            return Verdict::Stop;
        }
        let elapsed = now.saturating_duration_since(started);
        let ceiling = self.ceiling + self.rebuild_credit;
        if elapsed >= ceiling {
            self.stopped_at_ceiling = true;
            return Verdict::Stop;
        }
        let guest = elapsed.saturating_sub(self.waits().time);
        if guest >= self.limit {
            return Verdict::Stop;
        }
        // The epoch may move right after the deadline is set, so one more
        // tick than the wait needs keeps the next look from coming early.
        let mut wait = (self.limit - guest).min(ceiling - elapsed);
        if self.abort.is_some() {
            wait = wait.min(self.tick);
        }
        let tick = self.tick.as_nanos().max(1);
        Verdict::Continue(u64::try_from(wait.as_nanos().div_ceil(tick) + 1).unwrap_or(u64::MAX))
    }

    /// The running call may spend `time` on FTS5 rebuilds in all.
    pub(crate) fn allow_rebuilds(&mut self, time: Duration) {
        self.rebuild_total = time;
        self.rebuild_left = time;
    }

    /// What the running call may still spend on FTS5 rebuilds.
    pub(crate) fn rebuild_time_left(&self) -> Duration {
        self.rebuild_left
    }

    /// The most the running call may spend on FTS5 rebuilds in all.
    pub(crate) fn rebuild_total(&self) -> Duration {
        self.rebuild_total
    }

    /// An FTS5 rebuild of the running call ran for `ran`. What it ran of
    /// the call's time for rebuilds is not the guest's compute and does not
    /// count against the ceiling; what it ran past that time does, as time
    /// in a statement always does.
    pub(crate) fn rebuild_ran(&mut self, ran: Duration) {
        let credited = ran.min(self.rebuild_left);
        self.rebuild_left -= credited;
        self.rebuild_credit += credited;
        self.waits().time += credited;
    }

    /// An FTS5 rebuild of the call was given up at the end of its time.
    pub(crate) fn mark_rebuild_ran_out(&mut self) {
        self.rebuild_ran_out = true;
    }

    /// Whether the call ended in an FTS5 rebuild that used up its time.
    pub(crate) fn rebuild_ran_out(&self) -> bool {
        self.rebuild_ran_out
    }

    /// The call ran into its ceiling outside the epoch deadline, in a wait
    /// that the host ended.
    pub(crate) fn mark_ceiling_reached(&mut self) {
        self.stopped_at_ceiling = true;
    }

    /// Whether the last stop was the ceiling, not the guest's own time.
    pub(crate) fn stopped_at_ceiling(&self) -> bool {
        self.stopped_at_ceiling
    }

    /// The ceiling of the running call.
    pub(crate) fn ceiling(&self) -> Duration {
        self.ceiling
    }

    /// How much of its own compute the running call has left: the limit
    /// less the time since the start that was not spent waiting in the
    /// host. `None` when no call runs.
    pub(crate) fn guest_time_left(&self, now: Instant) -> Option<Duration> {
        let started = self.started?;
        let elapsed = now.saturating_duration_since(started);
        let guest = elapsed.saturating_sub(self.waits().time);
        Some(self.limit.saturating_sub(guest))
    }

    /// The instant the running call reaches its ceiling. `None` before the
    /// first call; after a call ends, the ceiling of that call, since host
    /// imports run only inside a call.
    pub(crate) fn ceiling_deadline(&self) -> Option<Instant> {
        self.started
            .map(|started| started + self.ceiling + self.rebuild_credit)
    }

    /// How long the running call may still take in all, host time included.
    /// `None` when no call runs.
    pub(crate) fn remaining_ceiling(&self, now: Instant) -> Option<Duration> {
        let started = self.started?;
        Some(
            (self.ceiling + self.rebuild_credit)
                .saturating_sub(now.saturating_duration_since(started)),
        )
    }
}

fn enter_wait(waits: &mut HostWaits, now: Instant) {
    if waits.depth == 0 {
        waits.entered = Some(now);
    }
    waits.depth += 1;
}

fn leave_wait(waits: &mut HostWaits, now: Instant) {
    waits.depth = waits.depth.saturating_sub(1);
    if waits.depth == 0
        && let Some(entered) = waits.entered.take()
    {
        waits.time += now.saturating_duration_since(entered);
    }
}

/// A wait in a host import, credited to the call when the guard drops.
#[must_use = "the wait is credited when the guard drops, so hold it for the wait"]
pub(crate) struct HostWait {
    waits: Arc<Mutex<HostWaits>>,
}

impl Drop for HostWait {
    fn drop(&mut self) {
        let mut waits = self
            .waits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        leave_wait(&mut waits, Instant::now());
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
    ///
    /// The call gets the time for FTS5 rebuilds that its class has
    /// (`GuestLimits::rebuild_for`).
    pub(crate) fn begin(
        &self,
        store: &mut Store<GadgetState>,
        class: CallClass,
        call: &'static str,
        report: Arc<dyn SlowCallReport>,
    ) -> RunningCall {
        self.begin_with(store, class, self.limits.rebuild_for(class), call, report)
    }

    /// [`CallTiming::begin`] for the instantiation of a component, a long
    /// call that has no time for FTS5 rebuilds: no export of the gadget runs
    /// yet, and what runs is the component's own start.
    pub(crate) fn begin_instantiation(
        &self,
        store: &mut Store<GadgetState>,
        report: Arc<dyn SlowCallReport>,
    ) -> RunningCall {
        self.begin_with(store, CallClass::Long, Duration::ZERO, "start", report)
    }

    /// Prepares `store` for a call of `class` with `rebuilds` of time for
    /// FTS5 rebuilds on top of its limit.
    fn begin_with(
        &self,
        store: &mut Store<GadgetState>,
        class: CallClass,
        rebuilds: Duration,
        call: &'static str,
        report: Arc<dyn SlowCallReport>,
    ) -> RunningCall {
        let mut running = self.ticker.call_started();
        if let Some(slow_after) = self.limits.slow_after(class) {
            running.watching = Some(self.watch.watch(
                Instant::now(),
                slow_after,
                self.limits.limit(class),
                rebuilds,
                call,
                report,
            ));
        }
        store.data_mut().budget.start(
            Instant::now(),
            self.limits.limit(class),
            self.limits.host_allowance,
        );
        store.data_mut().budget.allow_rebuilds(rebuilds);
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
    /// Kept so a test can wait for the thread to end; the program detaches it.
    #[cfg(test)]
    thread: Mutex<Option<JoinHandle<()>>>,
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
        mut on_tick: impl FnMut() -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        let clock = Arc::new(EpochClock {
            state: Mutex::new(ClockState::default()),
            changed: Condvar::new(),
        });
        let thread_clock = Arc::clone(&clock);
        let thread = std::thread::Builder::new()
            .name("torchsnap-epoch".into())
            .spawn(move || tick_while_calls_run(&thread_clock, tick, &mut on_tick))?;
        #[cfg(not(test))]
        drop(thread);
        Ok(Self {
            clock,
            #[cfg(test)]
            thread: Mutex::new(Some(thread)),
        })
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

    /// Close the ticker and wait for its thread to end.
    #[cfg(test)]
    pub(crate) fn close_and_join(&self) {
        self.close();
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(thread) = thread {
            thread.join().expect("the ticker thread does not panic");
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
