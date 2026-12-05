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
const CALL_GRACE: Duration = Duration::from_millis(1_000);

/// A budget for a call that starts at the returned instant.
fn budget() -> (CallBudget, Instant) {
    let t0 = Instant::now();
    let mut budget = CallBudget::new(Duration::from_millis(5));
    budget.start(t0, CALL_TIMEOUT, CALL_GRACE);
    (budget, t0)
}

fn after(t0: Instant, millis: u64) -> Instant {
    t0 + Duration::from_millis(millis)
}

// ---- FTS5 rebuilds ------------------------------------------

const REBUILD_DURATION: Duration = Duration::from_millis(10_000);

#[test]
fn a_rebuild_is_not_guest_time_and_lifts_the_ceiling_by_what_it_ran() {
    let (mut budget, t0) = budget();
    budget.allow_rebuilds(REBUILD_DURATION);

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
    budget.allow_rebuilds(REBUILD_DURATION);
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
    budget.allow_rebuilds(REBUILD_DURATION);

    budget.rebuild_ran(Duration::from_millis(5_000));

    assert_eq!(budget.ceiling(), CALL_TIMEOUT + CALL_GRACE);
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
    budget.allow_rebuilds(REBUILD_DURATION);
    budget.rebuild_ran(Duration::from_millis(500));
    budget.mark_rebuild_ran_out();
    assert_eq!(budget.rebuild_total(), REBUILD_DURATION);
    assert!(budget.rebuild_ran_out());

    budget.start(after(t0, 100), CALL_TIMEOUT, CALL_GRACE);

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

#[test]
fn a_call_begins_with_the_time_for_rebuilds_of_its_class() {
    let (timing, thread) = timing();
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
    close_and_join(&timing, thread);
}

#[test]
fn the_instantiation_of_a_component_has_no_time_for_rebuilds() {
    let (timing, thread) = timing();
    let mut store = store();

    let _running = timing.begin_instantiation(&mut store, Arc::new(HeardRebuilds::default()));

    assert_eq!(store.data().budget.rebuild_time_left(), Duration::ZERO);
    assert_eq!(
        store.data().budget.ceiling(),
        GuestLimits::default().long + GuestLimits::default().host_allowance
    );
    close_and_join(&timing, thread);
}

#[test]
fn the_slow_report_of_a_call_hears_its_time_for_rebuilds() {
    let (timing, thread) = timing();
    for (rebuilds, instantiation) in [(Duration::from_secs(300), false), (Duration::ZERO, true)] {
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

    budget.start(after(t0, 2_000), CALL_TIMEOUT, CALL_GRACE);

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
    let deadline = Some(t0 + CALL_TIMEOUT + CALL_GRACE);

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
