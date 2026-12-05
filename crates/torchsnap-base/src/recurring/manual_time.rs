// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A hand-driven clock and timer set for tests of recurring work. Time
//! moves only when a test says so, so no test waits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{TimerCancel, Timers};

type Job = Box<dyn FnOnce() + Send>;

struct Armed {
    /// The monotonic time at which the job is due.
    due: Duration,
    delay: Duration,
    job: Job,
    cancelled: Arc<AtomicBool>,
}

struct State {
    wall: SystemTime,
    monotonic: Duration,
    armed: Vec<Armed>,
    /// One flag per job ever armed, in arming order.
    flags: Vec<Arc<AtomicBool>>,
    blocking_runs: usize,
}

/// Timers and a wall clock that a test moves by hand. `advance` moves both
/// clocks together, `sleep_through` moves only the wall clock as a sleeping
/// Mac does.
pub struct ManualTime {
    state: Mutex<State>,
}

impl ManualTime {
    /// A clock that reads `wall` and has armed nothing.
    pub fn at(wall: SystemTime) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                wall,
                monotonic: Duration::ZERO,
                armed: Vec::new(),
                flags: Vec::new(),
                blocking_runs: 0,
            }),
        })
    }

    /// A clock that reads the Unix epoch plus `seconds`.
    pub fn at_epoch_plus(seconds: u64) -> Arc<Self> {
        Self::at(UNIX_EPOCH + Duration::from_secs(seconds))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("the test lock is never poisoned")
    }

    /// Lets `elapsed` pass on both clocks and fires every job that falls due,
    /// in due order, including the jobs those arm if they fall due as well.
    pub fn advance(&self, elapsed: Duration) {
        let target = self.lock().monotonic + elapsed;
        loop {
            let next = {
                let mut state = self.lock();
                let earliest = state
                    .armed
                    .iter()
                    .enumerate()
                    .filter(|(_, armed)| armed.due <= target)
                    .min_by_key(|(_, armed)| armed.due)
                    .map(|(index, _)| index);
                earliest.map(|index| {
                    let armed = state.armed.remove(index);
                    let step = armed.due.saturating_sub(state.monotonic);
                    state.monotonic += step;
                    state.wall += step;
                    armed
                })
            };
            match next {
                Some(armed) if !armed.cancelled.load(Ordering::SeqCst) => (armed.job)(),
                Some(_) => {}
                None => break,
            }
        }
        let mut state = self.lock();
        let rest = target.saturating_sub(state.monotonic);
        state.monotonic = target;
        state.wall += rest;
    }

    /// Moves the wall clock alone, as a Mac that slept does: the monotonic
    /// clock did not count the time, so no armed job falls due.
    pub fn sleep_through(&self, elapsed: Duration) {
        self.lock().wall += elapsed;
    }

    /// Sets the wall clock to `time`, as a person or a time server does.
    pub fn set_wall(&self, time: SystemTime) {
        self.lock().wall = time;
    }

    /// Fires every job armed so far once, cancelled ones included, and moves
    /// both clocks by the delay of each. Jobs they arm wait. Returns the
    /// delays in arming order.
    pub fn fire_all(&self) -> Vec<Duration> {
        let jobs = std::mem::take(&mut self.lock().armed);
        let delays = jobs.iter().map(|armed| armed.delay).collect();
        for armed in jobs {
            {
                let mut state = self.lock();
                state.monotonic += armed.delay;
                state.wall += armed.delay;
            }
            (armed.job)();
        }
        delays
    }

    /// How many jobs went through `run_blocking`.
    pub fn blocking_runs(&self) -> usize {
        self.lock().blocking_runs
    }

    /// How many jobs wait, cancelled ones included.
    pub fn armed(&self) -> usize {
        self.lock().armed.len()
    }

    /// How many jobs wait and were not cancelled.
    pub fn armed_live(&self) -> usize {
        self.lock()
            .armed
            .iter()
            .filter(|armed| !armed.cancelled.load(Ordering::SeqCst))
            .count()
    }

    /// The delays of the jobs that wait, in arming order.
    pub fn delays(&self) -> Vec<Duration> {
        self.lock().armed.iter().map(|armed| armed.delay).collect()
    }

    /// Which of the jobs armed so far were cancelled, in arming order.
    pub fn cancelled(&self) -> Vec<bool> {
        self.lock()
            .flags
            .iter()
            .map(|flag| flag.load(Ordering::SeqCst))
            .collect()
    }
}

impl Timers for ManualTime {
    fn after(&self, delay: Duration, job: Job) -> TimerCancel {
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut state = self.lock();
        let due = state.monotonic + delay;
        state.armed.push(Armed {
            due,
            delay,
            job,
            cancelled: Arc::clone(&cancelled),
        });
        state.flags.push(Arc::clone(&cancelled));
        TimerCancel::new(move || cancelled.store(true, Ordering::SeqCst))
    }

    fn wall_now(&self) -> SystemTime {
        self.lock().wall
    }

    /// Counts the job and runs it on the calling thread, so tests stay
    /// synchronous.
    fn run_blocking(&self, job: Job) {
        self.lock().blocking_runs += 1;
        job();
    }
}
