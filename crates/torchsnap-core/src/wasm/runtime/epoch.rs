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

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
#[cfg(test)]
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wasmtime::Store;

use super::limits::{CallClass, GuestLimits};
use super::state::GadgetState;

/// Starts the ticker's work for a guest call and sets its deadline.
pub(crate) struct CallTiming {
    ticker: EpochTicker,
    limits: GuestLimits,
}

impl CallTiming {
    pub(crate) fn new(ticker: EpochTicker, limits: GuestLimits) -> Self {
        Self { ticker, limits }
    }

    pub(crate) fn limits(&self) -> &GuestLimits {
        &self.limits
    }

    /// Prepare `store` for a guest call of `class`: the epoch ticks until
    /// the returned value drops, and the call traps when it has run for
    /// the class's limit. The deadline counts from now, so it is set
    /// before every call and before instantiating: a store that is idle
    /// has no standing deadline.
    pub(crate) fn begin(&self, store: &mut Store<GadgetState>, class: CallClass) -> RunningCall {
        let running = self.ticker.call_started();
        store.set_epoch_deadline(self.limits.deadline_ticks(class));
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

/// Keeps the ticker running for as long as it lives.
pub(crate) struct RunningCall {
    clock: Arc<EpochClock>,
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

    /// A ticker whose ticks arrive on a channel. The tick action ends when
    /// the receiver is gone.
    fn ticker_with_channel() -> (EpochTicker, mpsc::Receiver<()>) {
        let (sender, receiver) = mpsc::channel();
        let ticker = EpochTicker::start(TICK, move || sender.send(()).is_ok())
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
        // The tick that was already under way may still arrive.
        while ticks.recv_timeout(Duration::from_millis(50)).is_ok() {}

        let tick = ticks.recv_timeout(Duration::from_millis(200));

        assert!(tick.is_err(), "the ticker went on after the last call");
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
