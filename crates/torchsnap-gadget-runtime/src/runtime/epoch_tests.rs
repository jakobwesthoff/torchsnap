// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::sync::mpsc;
use std::thread::JoinHandle;

const TICK_INTERVAL: Duration = Duration::from_millis(5);

/// A ticker whose ticks arrive on a channel, each stamped with the
/// time it ran. The tick action ends when the receiver is gone.
fn ticker_with_channel() -> (EpochTicker, mpsc::Receiver<Instant>) {
    let (sender, receiver) = mpsc::channel();
    let ticker = EpochTicker::start(TICK_INTERVAL, move || sender.send(Instant::now()).is_ok())
        .expect("the ticker thread starts");
    (ticker, receiver)
}

/// A ticker like [`ticker_with_channel`] whose thread the test holds, to
/// wait for it to end.
fn joinable_ticker_with_channel() -> (EpochTicker, JoinHandle<()>, mpsc::Receiver<Instant>) {
    let (sender, receiver) = mpsc::channel();
    let (ticker, thread) =
        EpochTicker::start_joinable(TICK_INTERVAL, move || sender.send(Instant::now()).is_ok())
            .expect("the ticker thread starts");
    (ticker, thread, receiver)
}

/// Waits for the ticker thread to end, for at most ten seconds.
fn join(thread: JoinHandle<()>) {
    within(move || thread.join().expect("the ticker thread does not panic"));
}

fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(work()),
            "the test gave up waiting and dropped the receiver",
        );
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the work did not finish in time")
}

const CALL_TIMEOUT: Duration = Duration::from_millis(100);

/// A budget for a call that starts at the returned instant.
fn budget() -> (CallBudget, Instant) {
    let t0 = Instant::now();
    let mut budget = CallBudget::new(Duration::from_millis(5));
    budget.start(t0, CALL_TIMEOUT);
    (budget, t0)
}

fn after(t0: Instant, millis: u64) -> Instant {
    t0 + Duration::from_millis(millis)
}

// ---- the limits a call begins with ------------------------

/// A slow report that nobody reads.
struct Unheard;

impl SlowCallReport for Unheard {
    fn slow(&self, _: &'static str, _: Duration, _: Duration) {}

    fn ended(&self, _: &'static str, _: Duration, _: super::super::slow::Ended) {}
}

/// The timing of a ticker that always goes on, and the ticker's thread.
fn timing() -> (CallTiming, JoinHandle<()>) {
    let (ticker, thread) =
        EpochTicker::start_joinable(TICK_INTERVAL, || true).expect("the ticker thread starts");
    (
        CallTiming::new(ticker, GuestLimits::default(), Arc::default()),
        thread,
    )
}

/// Closes the ticker of `timing` and waits for its thread.
fn close_and_join(timing: &CallTiming, thread: JoinHandle<()>) {
    timing.ticker.close();
    join(thread);
}

fn store() -> Store<GadgetState> {
    Store::new(
        &wasmtime::Engine::default(),
        GadgetState::default_for_test(),
    )
}

/// The time a call that began at `before` may last, read off its deadline.
fn time_allowed(store: &Store<GadgetState>, before: Instant) -> Duration {
    let deadline = store
        .data()
        .budget
        .deadline()
        .expect("the call's budget is started");
    deadline.saturating_duration_since(before)
}

#[test]
fn a_call_begins_with_the_wall_time_limit_of_its_class() {
    let (timing, thread) = timing();
    let limits = GuestLimits::default();
    for class in [CallClass::Long, CallClass::Quick, CallClass::Teardown] {
        let mut store = store();
        let before = Instant::now();

        let _running = timing.begin(&mut store, class, "update", Arc::new(Unheard));

        let allowed = time_allowed(&store, before);
        assert!(
            allowed >= limits.limit(class)
                && allowed <= limits.limit(class) + Duration::from_secs(1),
            "{class:?}: {allowed:?} for a limit of {:?}",
            limits.limit(class)
        );
    }
    close_and_join(&timing, thread);
}

/// A slow report that keeps the calls it was told are slow.
#[derive(Default)]
struct Slow(std::sync::Mutex<Vec<&'static str>>);

impl SlowCallReport for Slow {
    fn slow(&self, call: &'static str, _: Duration, _: Duration) {
        self.0.lock().expect("not poisoned").push(call);
    }

    fn ended(&self, _: &'static str, _: Duration, _: super::super::slow::Ended) {}
}

/// The watch of slow calls reads the clock of the call's budget, so what
/// holds that clock holds the slow time too.
#[test]
fn a_call_whose_clock_is_held_does_not_become_slow() {
    let (ticker, thread) =
        EpochTicker::start_joinable(TICK_INTERVAL, || true).expect("the ticker thread starts");
    let watch = Arc::new(SlowWatch::default());
    let timing = CallTiming::new(ticker, GuestLimits::default(), Arc::clone(&watch));
    let mut store = store();
    let report = Arc::new(Slow::default());
    let _running = timing.begin(
        &mut store,
        CallClass::Long,
        "update",
        Arc::clone(&report) as _,
    );
    let _held = store
        .data()
        .budget
        .hold(Instant::now())
        .expect("a long call may be held");

    watch.look(Instant::now() + Duration::from_secs(3_600));

    assert_eq!(*report.0.lock().expect("not poisoned"), Vec::<&str>::new());
    close_and_join(&timing, thread);
}

#[test]
fn the_instantiation_of_a_component_begins_as_a_long_call() {
    let (timing, thread) = timing();
    let mut store = store();
    let before = Instant::now();

    let _running = timing.begin_instantiation(&mut store, Arc::new(Unheard));

    let allowed = time_allowed(&store, before);
    let long = GuestLimits::default().long;
    assert!(
        allowed >= long && allowed <= long + Duration::from_secs(1),
        "{allowed:?} for a limit of {long:?}"
    );
    close_and_join(&timing, thread);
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
}

#[test]
fn time_waiting_in_the_host_counts_like_any_other_time() {
    let (mut budget, t0) = budget();

    // The budget knows no waits: 90 ms after the start 10 ms are left,
    // whatever the guest did meanwhile.
    assert_eq!(budget.verdict(after(t0, 90)), Verdict::Continue(3));
    assert_eq!(budget.verdict(after(t0, 100)), Verdict::Stop);
}

/// 40 ms of the 100 are used when the clock is held for 5 s.
#[test]
fn time_that_held_the_clock_does_not_count() {
    let (mut budget, t0) = budget();

    let held = budget.hold(after(t0, 40)).expect("the call may be held");
    assert_eq!(
        budget.remaining(after(t0, 3_000)),
        Some(Duration::from_millis(60))
    );
    held.end_at(after(t0, 5_040));

    assert_eq!(budget.verdict(after(t0, 5_040)), Verdict::Continue(13));
    assert_eq!(budget.deadline(), Some(after(t0, 5_100)));
    assert_eq!(budget.verdict(after(t0, 5_100)), Verdict::Stop);
}

#[test]
fn a_call_that_forbids_a_hold_is_not_held() {
    let (mut budget, t0) = budget();

    budget.forbid_hold();

    assert!(budget.hold(after(t0, 40)).is_none());
}

#[test]
fn the_time_left_shrinks_with_the_call_and_ends_at_zero() {
    let (budget, t0) = budget();

    assert_eq!(
        budget.remaining(after(t0, 30)),
        Some(Duration::from_millis(70))
    );
    assert_eq!(budget.remaining(after(t0, 5_000)), Some(Duration::ZERO));
}

#[test]
fn no_time_is_left_to_a_call_that_has_not_started() {
    let (_budget, t0) = budget();

    assert_eq!(
        CallBudget::new(Duration::from_millis(5)).remaining(t0),
        None
    );
}

#[test]
fn a_call_that_has_not_started_is_stopped_at_any_look() {
    let (_budget, t0) = budget();
    let mut idle = CallBudget::new(Duration::from_millis(5));

    assert_eq!(idle.verdict(t0), Verdict::Stop);
}

#[test]
fn a_new_call_starts_with_a_clean_budget() {
    let (mut budget, t0) = budget();
    assert_eq!(budget.verdict(after(t0, 1_100)), Verdict::Stop);

    budget.start(after(t0, 2_000), CALL_TIMEOUT);

    assert_eq!(budget.verdict(after(t0, 2_040)), Verdict::Continue(13));
}

#[test]
fn the_deadline_is_the_start_plus_the_limit_and_outlasts_the_call() {
    let (mut budget, t0) = budget();
    let deadline = Some(t0 + CALL_TIMEOUT);

    assert_eq!(budget.deadline(), deadline);
    assert_eq!(budget.verdict(after(t0, 5_000)), Verdict::Stop);
    assert_eq!(budget.deadline(), deadline);
    assert_eq!(CallBudget::new(Duration::from_millis(5)).deadline(), None);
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
    let late_ticks = std::iter::from_fn(|| ticks.recv_timeout(TICK_INTERVAL * 20).ok())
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
    let (ticker, thread, _ticks) = joinable_ticker_with_channel();

    drop(ticker);

    join(thread);
}

/// An interval no test waits for. A thread that sleeps one interval before
/// it looks again can only be cut short by being told. Half of it is the
/// bound for the thread's exit, which takes microseconds, so it leaves
/// room for a loaded machine.
const LONG_TICK_INTERVAL: Duration = Duration::from_secs(1);

/// Runs a ticker of [`LONG_TICK_INTERVAL`] through its first tick, so its thread now
/// waits a whole interval for the next one. `end` then ends the ticker, and
/// the thread must follow within half an interval.
fn assert_the_thread_leaves_its_wait_when(end: impl FnOnce(EpochTicker)) {
    let (sender, ticks) = mpsc::channel();
    let (ticker, thread) =
        EpochTicker::start_joinable(LONG_TICK_INTERVAL, move || sender.send(()).is_ok())
            .expect("the ticker thread starts");
    let _call = ticker.call_started();
    ticks
        .recv_timeout(Duration::from_secs(10))
        .expect("the first tick arrives");

    let ended_at = Instant::now();
    end(ticker);
    join(thread);

    assert!(
        ended_at.elapsed() < LONG_TICK_INTERVAL / 2,
        "the thread waited for its next tick: {:?}",
        ended_at.elapsed()
    );
}

#[test]
fn closing_the_ticker_ends_the_wait_for_the_next_tick() {
    assert_the_thread_leaves_its_wait_when(|ticker| ticker.close());
}

#[test]
fn dropping_the_ticker_ends_the_wait_for_the_next_tick() {
    assert_the_thread_leaves_its_wait_when(drop);
}

#[test]
fn the_thread_ends_when_the_tick_action_has_nothing_left_to_tick() {
    let (ticker, thread, ticks) = joinable_ticker_with_channel();
    let _call = ticker.call_started();
    drop(ticks);

    join(thread);
}
