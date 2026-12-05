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
mod tests {
    use super::*;
    use std::sync::mpsc;

    const TICK: Duration = Duration::from_millis(5);

    /// A ticker whose ticks arrive on a channel, each stamped with the
    /// time it ran. The tick action ends when the receiver is gone.
    fn ticker_with_channel() -> (EpochTicker, mpsc::Receiver<Instant>) {
        let (sender, receiver) = mpsc::channel();
        let ticker = EpochTicker::start(TICK, move || sender.send(Instant::now()).is_ok())
            .expect("the ticker thread starts");
        (ticker, receiver)
    }

    fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            crate::best_effort::discard(
                sender.send(work()),
                "the test gave up waiting and dropped the receiver",
            );
        });
        receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the work did not finish in time")
    }

    const LIMIT: Duration = Duration::from_millis(100);
    const ALLOWANCE: Duration = Duration::from_millis(1_000);

    /// A budget for a call that starts at the returned instant.
    fn budget() -> (CallBudget, Instant) {
        let t0 = Instant::now();
        let mut budget = CallBudget::new(Duration::from_millis(5));
        budget.start(t0, LIMIT, ALLOWANCE);
        (budget, t0)
    }

    fn after(t0: Instant, millis: u64) -> Instant {
        t0 + Duration::from_millis(millis)
    }

    // ---- FTS5 rebuilds ------------------------------------------

    const REBUILD: Duration = Duration::from_millis(10_000);

    #[test]
    fn a_rebuild_is_not_guest_time_and_lifts_the_ceiling_by_what_it_ran() {
        let (mut budget, t0) = budget();
        budget.allow_rebuilds(REBUILD);

        budget.rebuild_ran(Duration::from_millis(5_000));

        assert_eq!(budget.rebuild_time_left(), Duration::from_millis(5_000));
        // 5 050 ms after the start: far past the limit and the ceiling of
        // 1 100 ms, but 5 000 of them were the rebuild's.
        let now = after(t0, 5_050);
        assert!(matches!(budget.verdict(now), Verdict::Continue(_)));
        assert_eq!(budget.guest_time_left(now), Some(Duration::from_millis(50)));
        assert_eq!(
            budget.remaining_ceiling(now),
            Some(Duration::from_millis(1_050))
        );
        assert_eq!(budget.ceiling_deadline(), Some(after(t0, 6_100)));
    }

    #[test]
    fn a_call_still_stops_at_its_ceiling_after_a_rebuild() {
        let (mut budget, t0) = budget();
        budget.allow_rebuilds(REBUILD);
        budget.rebuild_ran(Duration::from_millis(5_000));

        assert_eq!(budget.verdict(after(t0, 6_100)), Verdict::Stop);

        assert!(budget.stopped_at_ceiling());
    }

    #[test]
    fn a_rebuild_that_ran_past_its_time_credits_only_the_time_it_had() {
        let (mut budget, t0) = budget();
        budget.allow_rebuilds(Duration::from_millis(1_000));

        budget.rebuild_ran(Duration::from_millis(1_250));

        assert_eq!(budget.rebuild_time_left(), Duration::ZERO);
        assert_eq!(budget.ceiling_deadline(), Some(after(t0, 2_100)));
        // Nothing is left to credit, so a second rebuild adds nothing.
        budget.rebuild_ran(Duration::from_millis(500));
        assert_eq!(budget.ceiling_deadline(), Some(after(t0, 2_100)));
    }

    #[test]
    fn the_ceiling_a_stop_names_does_not_count_the_rebuild_time() {
        let (mut budget, _t0) = budget();
        budget.allow_rebuilds(REBUILD);

        budget.rebuild_ran(Duration::from_millis(5_000));

        assert_eq!(budget.ceiling(), LIMIT + ALLOWANCE);
    }

    #[test]
    fn a_call_that_may_not_rebuild_credits_nothing() {
        let (mut budget, t0) = budget();

        budget.rebuild_ran(Duration::from_millis(500));

        assert_eq!(budget.rebuild_time_left(), Duration::ZERO);
        assert_eq!(budget.ceiling_deadline(), Some(after(t0, 1_100)));
    }

    #[test]
    fn the_time_for_rebuilds_belongs_to_one_call() {
        let (mut budget, t0) = budget();
        budget.allow_rebuilds(REBUILD);
        budget.rebuild_ran(Duration::from_millis(500));
        budget.mark_rebuild_ran_out();
        assert_eq!(budget.rebuild_total(), REBUILD);
        assert!(budget.rebuild_ran_out());

        budget.start(after(t0, 100), LIMIT, ALLOWANCE);

        assert_eq!(budget.rebuild_time_left(), Duration::ZERO);
        assert!(!budget.rebuild_ran_out());
        assert_eq!(budget.ceiling_deadline(), Some(after(t0, 1_200)));
    }

    // ---- the time for rebuilds a call begins with -------------

    /// Hears the slow report of a call and keeps the time for rebuilds it
    /// was told.
    #[derive(Default)]
    struct HeardRebuilds(Mutex<Vec<Duration>>);

    impl SlowCallReport for HeardRebuilds {
        fn slow(&self, _: &'static str, _: Duration, _: Duration, rebuilds: Duration) {
            self.0.lock().expect("not poisoned").push(rebuilds);
        }

        fn ended(&self, _: &'static str, _: Duration, _: super::super::slow::Ended) {}
    }

    fn timing() -> CallTiming {
        let ticker = EpochTicker::start(TICK, || true).expect("the ticker thread starts");
        CallTiming::new(ticker, GuestLimits::default(), Arc::default())
    }

    fn store() -> Store<GadgetState> {
        Store::new(
            &wasmtime::Engine::default(),
            GadgetState::default_for_test(),
        )
    }

    #[test]
    fn a_call_begins_with_the_time_for_rebuilds_of_its_class() {
        let timing = timing();
        for (class, rebuilds) in [
            (CallClass::Long, Duration::from_secs(300)),
            (CallClass::Quick, Duration::ZERO),
            (CallClass::Teardown, Duration::ZERO),
        ] {
            let mut store = store();

            let _running = timing.begin(
                &mut store,
                class,
                "update",
                Arc::new(HeardRebuilds::default()),
            );

            let budget = &store.data().budget;
            assert_eq!(budget.rebuild_time_left(), rebuilds, "{class:?}");
            assert_eq!(budget.rebuild_total(), rebuilds, "{class:?}");
        }
        timing.ticker.close_and_join();
    }

    #[test]
    fn the_instantiation_of_a_component_has_no_time_for_rebuilds() {
        let timing = timing();
        let mut store = store();

        let _running = timing.begin_instantiation(&mut store, Arc::new(HeardRebuilds::default()));

        assert_eq!(store.data().budget.rebuild_time_left(), Duration::ZERO);
        assert_eq!(
            store.data().budget.ceiling(),
            GuestLimits::default().long + GuestLimits::default().host_allowance
        );
        timing.ticker.close_and_join();
    }

    #[test]
    fn the_slow_report_of_a_call_hears_its_time_for_rebuilds() {
        let timing = timing();
        for (rebuilds, instantiation) in [(Duration::from_secs(300), false), (Duration::ZERO, true)]
        {
            let heard = Arc::new(HeardRebuilds::default());
            let mut store = store();
            let running = if instantiation {
                timing.begin_instantiation(&mut store, heard.clone())
            } else {
                timing.begin(&mut store, CallClass::Long, "update", heard.clone())
            };

            timing.watch.look(Instant::now() + Duration::from_secs(11));
            drop(running);

            assert_eq!(*heard.0.lock().expect("not poisoned"), [rebuilds]);
        }
        timing.ticker.close_and_join();
    }

    #[test]
    fn a_call_with_time_left_is_given_another_look_one_tick_late() {
        let (mut budget, t0) = budget();

        // 40 ms used, 60 ms left: 12 ticks of 5 ms, and one more.
        assert_eq!(budget.verdict(after(t0, 40)), Verdict::Continue(13));
    }

    #[test]
    fn an_abort_stops_a_call_that_has_time_left() {
        let (mut budget, t0) = budget();
        let abort = budget.abort_handle();

        assert_eq!(budget.verdict(after(t0, 10)), Verdict::Continue(2));
        abort.set();

        assert_eq!(budget.verdict(after(t0, 11)), Verdict::Stop);
        assert!(budget.aborted());
        assert!(!budget.stopped_at_ceiling());
    }

    /// The wait ends whether the signal is set before or after it starts
    /// to wait.
    #[tokio::test]
    async fn a_waiting_task_wakes_when_the_signal_is_set() {
        let signal = Arc::new(AbortSignal::default());
        let waiting = tokio::spawn({
            let signal = Arc::clone(&signal);
            async move { signal.wait().await }
        });
        tokio::task::yield_now().await;

        signal.set();

        tokio::time::timeout(Duration::from_secs(10), waiting)
            .await
            .expect("the wait ends")
            .expect("the task does not panic");
        tokio::time::timeout(Duration::from_secs(10), signal.wait())
            .await
            .expect("a signal that is already set ends a new wait at once");
    }

    #[test]
    fn a_call_that_can_be_aborted_is_looked_at_every_tick() {
        let (mut budget, t0) = budget();
        let _abort = budget.abort_handle();

        // 60 ms are left, but an abort must not wait for them: one tick of
        // 5 ms, and one more.
        assert_eq!(budget.verdict(after(t0, 40)), Verdict::Continue(2));
    }

    #[test]
    fn a_call_that_used_its_limit_is_stopped() {
        let (mut budget, t0) = budget();

        assert_eq!(budget.verdict(after(t0, 100)), Verdict::Stop);
        assert!(!budget.stopped_at_ceiling());
    }

    #[test]
    fn time_in_the_host_is_not_charged_to_the_limit() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 10));
        budget.returned_from_host(after(t0, 410));

        // 410 ms in all, 400 of them in the host: 10 ms of guest time.
        assert_eq!(budget.verdict(after(t0, 410)), Verdict::Continue(19));
        // 90 ms of compute later the guest has used its 100 ms.
        assert_eq!(budget.verdict(after(t0, 500)), Verdict::Stop);
    }

    #[test]
    fn the_guest_time_left_leaves_out_the_waits() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 10));
        budget.returned_from_host(after(t0, 410));

        // 450 ms in all, 400 of them waiting: 50 ms of guest time used.
        assert_eq!(
            budget.guest_time_left(after(t0, 450)),
            Some(Duration::from_millis(50))
        );
        assert_eq!(
            budget.guest_time_left(after(t0, 5_000)),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn no_guest_time_is_left_to_a_call_that_has_not_started() {
        let (_budget, t0) = budget();

        assert_eq!(
            CallBudget::new(Duration::from_millis(5)).guest_time_left(t0),
            None
        );
    }

    #[test]
    fn a_call_that_has_not_started_is_stopped_at_any_look() {
        let (_budget, t0) = budget();
        let mut idle = CallBudget::new(Duration::from_millis(5));

        assert_eq!(idle.verdict(t0), Verdict::Stop);
        assert!(!idle.stopped_at_ceiling());
    }

    #[test]
    fn a_wait_guard_is_open_until_it_drops() {
        let (budget, _t0) = budget();

        let outer = budget.host_wait();
        let inner = budget.host_wait();
        assert_eq!(budget.waits().depth, 2);
        drop(inner);
        assert_eq!(budget.waits().depth, 1);
        drop(outer);

        assert_eq!(budget.waits().depth, 0);
        assert!(budget.waits().entered.is_none());
    }

    #[test]
    fn a_wait_that_began_before_a_new_call_does_not_carry_over() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 0));
        budget.returned_from_host(after(t0, 300));

        budget.start(
            after(t0, 400),
            Duration::from_millis(100),
            Duration::from_secs(1),
        );

        assert_eq!(budget.waits().time, Duration::ZERO);
    }

    #[test]
    fn time_in_the_host_is_charged_to_the_ceiling() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 10));
        budget.returned_from_host(after(t0, 1_100));

        assert_eq!(budget.verdict(after(t0, 1_100)), Verdict::Stop);
        assert!(budget.stopped_at_ceiling());
    }

    #[test]
    fn the_next_look_never_goes_past_the_ceiling() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 0));
        budget.returned_from_host(after(t0, 1_050));

        // 50 ms to the ceiling: 10 ticks, and one more, not the 100 ms of
        // guest time that are left.
        assert_eq!(budget.verdict(after(t0, 1_050)), Verdict::Continue(11));
    }

    #[test]
    fn nested_host_calls_count_once() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 0));
        budget.entering_host(after(t0, 100));
        budget.returned_from_host(after(t0, 200));
        budget.returned_from_host(after(t0, 300));

        assert_eq!(budget.verdict(after(t0, 300)), Verdict::Continue(21));
    }

    #[test]
    fn a_wait_the_host_ended_counts_as_reaching_the_ceiling() {
        let (mut budget, _t0) = budget();

        budget.mark_ceiling_reached();

        assert!(budget.stopped_at_ceiling());
    }

    #[test]
    fn a_new_call_starts_with_a_clean_budget() {
        let (mut budget, t0) = budget();
        budget.entering_host(after(t0, 0));
        budget.returned_from_host(after(t0, 1_100));
        assert_eq!(budget.verdict(after(t0, 1_100)), Verdict::Stop);

        budget.start(after(t0, 2_000), LIMIT, ALLOWANCE);

        assert_eq!(budget.verdict(after(t0, 2_040)), Verdict::Continue(13));
        assert!(!budget.stopped_at_ceiling());
    }

    #[test]
    fn the_ceiling_left_shrinks_with_the_call() {
        let (budget, t0) = budget();

        assert_eq!(
            budget.remaining_ceiling(after(t0, 300)),
            Some(Duration::from_millis(800))
        );
        assert_eq!(
            budget.remaining_ceiling(after(t0, 5_000)),
            Some(Duration::ZERO)
        );
        assert_eq!(
            CallBudget::new(Duration::from_millis(5)).remaining_ceiling(t0),
            None
        );
    }

    #[test]
    fn the_ceiling_deadline_is_the_start_plus_the_ceiling_and_outlasts_the_call() {
        let (mut budget, t0) = budget();
        let deadline = Some(t0 + LIMIT + ALLOWANCE);

        assert_eq!(budget.ceiling_deadline(), deadline);
        assert_eq!(budget.verdict(after(t0, 5_000)), Verdict::Stop);
        assert_eq!(budget.ceiling_deadline(), deadline);
        assert_eq!(
            CallBudget::new(Duration::from_millis(5)).ceiling_deadline(),
            None
        );
    }

    #[test]
    fn it_ticks_while_a_call_runs() {
        let (ticker, ticks) = ticker_with_channel();
        let _call = ticker.call_started();

        for _ in 0..3 {
            ticks
                .recv_timeout(Duration::from_secs(10))
                .expect("a tick arrives while a call runs");
        }
    }

    #[test]
    fn it_does_not_tick_while_no_call_runs() {
        let (_ticker, ticks) = ticker_with_channel();

        let tick = ticks.recv_timeout(Duration::from_millis(200));

        assert!(tick.is_err(), "an idle ticker ticked");
    }

    #[test]
    fn it_stops_ticking_when_the_last_call_ends() {
        let (ticker, ticks) = ticker_with_channel();
        let call = ticker.call_started();
        ticks
            .recv_timeout(Duration::from_secs(10))
            .expect("a tick arrives while a call runs");
        drop(call);
        let dropped_at = Instant::now();

        // Ticks that ran before the drop may still sit in the channel. Of
        // the ones that ran after it, the tick under way at the drop may be
        // one, and none may follow it.
        let late_ticks = std::iter::from_fn(|| ticks.recv_timeout(TICK * 20).ok())
            .take(10)
            .filter(|ran_at| *ran_at > dropped_at)
            .count();

        assert!(
            late_ticks <= 1,
            "the ticker went on after the last call: {late_ticks} ticks"
        );
    }

    #[test]
    fn it_keeps_ticking_while_any_call_runs() {
        let (ticker, ticks) = ticker_with_channel();
        let first = ticker.call_started();
        let _second = ticker.call_started();
        drop(first);

        ticks
            .recv_timeout(Duration::from_secs(10))
            .expect("a tick arrives while the second call runs");
    }

    #[test]
    fn an_idle_ticker_thread_ends_when_its_owner_drops() {
        let (ticker, _ticks) = ticker_with_channel();

        within(move || ticker.close_and_join());
    }

    #[test]
    fn the_thread_ends_when_the_tick_action_has_nothing_left_to_tick() {
        let (ticker, ticks) = ticker_with_channel();
        let _call = ticker.call_started();
        drop(ticks);

        within(move || {
            let thread = ticker
                .thread
                .lock()
                .expect("not poisoned")
                .take()
                .expect("the thread handle");
            thread.join().expect("the ticker thread does not panic");
        });
    }
}
