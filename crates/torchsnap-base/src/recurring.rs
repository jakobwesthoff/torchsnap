// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Recurring work on the wall clock
//
// Work that repeats (a gadget's timer, a cache's retention cleanup) runs
// on fixed points of the wall clock, `k * interval + offset`. The offset
// comes from a hash of the work's identity, so two jobs with the same
// interval do not run together, the same job runs at the same point
// after every restart, and nothing is stored or drawn at random. A Mac
// that slept through a slot runs the work at the first slot after it
// woke, because the slots hang on the wall clock and the waiting is
// split into short hops that look at it.
//
// Work that has to match the clock (a clock face, a short poll in an
// open view) asks for `Placement::Exactly` and gets the interval from
// the moment it was armed, counted on the monotonic clock.
// =========================================================

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The shortest and the longest wait of the window that "soon after start"
/// draws its first run from. The window is cut to the interval.
const START_WINDOW_SHORTEST: Duration = Duration::from_secs(60);
const START_WINDOW_LONGEST: Duration = Duration::from_secs(10 * 60);

/// The longest single wait of a work that sits on the wall clock. The
/// monotonic clock of a Mac stops while it sleeps, so a wait of half an
/// hour would end half an hour of awake time after the slot. Hops of this
/// length look at the wall clock again, which bounds the lateness after a
/// sleep.
const LONGEST_HOP: Duration = Duration::from_secs(60);

// =========================================================
// Slots
// =========================================================

/// The first slot of `identity` that lies after `now`: a time of the form
/// `k * interval + offset` since the Unix epoch, where `offset` is a hash
/// of `identity` spread over `[0, interval)`.
///
/// The hash is FNV-1a over the bytes of the identity with a splitmix64
/// finish. Both are written out here: `DefaultHasher` may change between
/// Rust versions, and a changed hash would move every slot. A time before
/// the epoch counts as the epoch, an interval of zero as one millisecond.
pub fn next_run_of(interval: Duration, identity: &str, now: SystemTime) -> SystemTime {
    let interval_ms = interval_milliseconds(interval);
    let offset_ms = i128::try_from(spread_hash(identity, SLOT_SALT) % interval_ms)
        .expect("an offset below an interval fits an i128");
    let slot_width = i128::try_from(interval_ms).expect("an interval fits an i128");
    let now_ms = i128::try_from(milliseconds_since_epoch(now)).expect("a time fits an i128");
    let slots_passed = (now_ms - offset_ms).div_euclid(slot_width) + 1;
    from_epoch_milliseconds(slots_passed * slot_width + offset_ms)
}

/// The time of the first "soon after start" run of `identity` for work
/// that started at `start`: one to ten minutes later, cut to the interval,
/// at a place in that window that a second hash of the identity picks.
pub fn first_run_after_start_of(
    interval: Duration,
    identity: &str,
    start: SystemTime,
) -> SystemTime {
    let shortest = START_WINDOW_SHORTEST.min(interval);
    let longest = START_WINDOW_LONGEST.min(interval);
    let width_ms = (longest - shortest).as_millis();
    let place_ms = if width_ms == 0 {
        0
    } else {
        spread_hash(identity, START_SALT) % width_ms
    };
    start + shortest + Duration::from_millis(u64::try_from(place_ms).expect("a window fits a u64"))
}

/// Keeps the slot of an identity apart from its place in the start window.
const SLOT_SALT: &str = "slot";
const START_SALT: &str = "start";

fn interval_milliseconds(interval: Duration) -> u128 {
    interval.as_millis().max(1)
}

fn milliseconds_since_epoch(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

fn from_epoch_milliseconds(milliseconds: i128) -> SystemTime {
    UNIX_EPOCH
        + Duration::from_millis(u64::try_from(milliseconds).expect("a slot lies after the epoch"))
}

fn spread_hash(identity: &str, salt: &str) -> u128 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for byte in salt.bytes().chain([0xff]).chain(identity.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    // FNV leaves the low bits of similar names alike; the finish of
    // splitmix64 mixes them before the hash is cut down to an interval.
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^= hash >> 31;
    u128::from(hash)
}

// =========================================================
// The seam to the clock
// =========================================================

/// Runs a closure after a delay and tells the wall clock. The host's
/// runtime in production, a test's hand in tests.
pub trait Timers: Send + Sync {
    /// Arms `job` and returns the handle that ends it before it fires.
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel;

    /// The wall clock the slots hang on.
    fn wall_now(&self) -> SystemTime {
        SystemTime::now()
    }

    /// Runs `job`, which blocks (SQL, file deletes), where blocking is
    /// allowed. The default runs it on the calling thread, which a test's
    /// hand wants; the host's runtime moves it to its blocking pool.
    fn run_blocking(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
}

/// Ends a timer that has not fired yet, so its task does not sleep out
/// the rest of a long delay. Dropping the handle leaves the timer armed.
pub struct TimerCancel(Option<Box<dyn FnOnce() + Send>>);

impl TimerCancel {
    pub fn new(cancel: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(cancel)))
    }

    /// For a fake timer nobody needs to end early.
    pub fn none() -> Self {
        Self(None)
    }

    pub fn cancel(self) {
        if let Some(cancel) = self.0 {
            cancel();
        }
    }
}

/// Runs a closure after a delay on the host's runtime.
pub struct RuntimeTimers;

impl Timers for RuntimeTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        let task = crate::runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            job();
        });
        let abort = task.abort_handle();
        TimerCancel::new(move || abort.abort())
    }

    fn run_blocking(&self, job: Box<dyn FnOnce() + Send>) {
        drop(crate::runtime::spawn_blocking(job));
    }
}

// =========================================================
// The service
// =========================================================

/// Where a recurring run sits in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// On the slots of the identity. `soon_after_start` adds a first run
    /// one to ten minutes after the work was registered.
    Spread { soon_after_start: bool },
    /// One interval after the previous run, from the moment the work was
    /// registered, counted on the monotonic clock.
    Exactly,
}

/// What a job says after a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterRun {
    Again,
    /// The work ends: nobody wants its runs any more.
    Stop,
}

/// The host service that schedules and wakes all recurring work: the
/// gadgets' timers and the host's own jobs. It is a cheap handle onto the
/// timers it runs on, so every client of one process shares the one
/// clock.
#[derive(Clone)]
pub struct RecurringWork {
    timers: Arc<dyn Timers>,
    /// Whose work this is, as the first part of every identity: the id of
    /// a gadget, empty for the host.
    owner: Arc<str>,
}

impl RecurringWork {
    /// The service on the host's runtime and the system clock.
    pub fn system() -> Self {
        Self::new(Arc::new(RuntimeTimers))
    }

    pub fn new(timers: Arc<dyn Timers>) -> Self {
        Self {
            timers,
            owner: Arc::from(""),
        }
    }

    /// The same service for the work of `owner` (a gadget id): its
    /// identities start with it, so two gadgets that use the same name get
    /// different slots.
    #[must_use]
    pub fn owned_by(&self, owner: &str) -> Self {
        Self {
            timers: Arc::clone(&self.timers),
            owner: Arc::from(owner),
        }
    }

    /// Registers `job` to run every `interval`, at `placement`. The work
    /// runs until the returned handle is dropped or the job says `Stop`.
    /// `name` is part of the identity that picks the slot. A job runs on
    /// the thread of the timers, so it only posts work and stays short;
    /// work that blocks goes through [`RecurringWork::register_host_job`].
    #[must_use = "dropping the handle ends the work"]
    pub fn register(
        &self,
        name: &str,
        interval: Duration,
        placement: Placement,
        job: impl Fn() -> AfterRun + Send + Sync + 'static,
    ) -> RecurringRun {
        let run = Arc::new(Run {
            timers: Arc::clone(&self.timers),
            identity: format!("{}\0{name}", self.owner),
            interval,
            job: Box::new(job),
            stopped: AtomicBool::new(false),
            armed: Mutex::new(None),
        });
        let now = self.timers.wall_now();
        match placement {
            Placement::Exactly => run.arm_exact(),
            Placement::Spread { soon_after_start } => {
                let first = if soon_after_start {
                    first_run_after_start_of(interval, &run.identity, now)
                } else {
                    next_run_of(interval, &run.identity, now)
                };
                run.arm_until(first);
            }
        }
        RecurringRun(run)
    }

    /// For the host's own jobs, which never stop by themselves: `job` every
    /// `interval` on the slots of `name`, with a first run soon after start.
    /// The job blocks (SQL, file deletes), so it runs through
    /// [`Timers::run_blocking`], while the timer thread arms the next slot
    /// at once. A run that is still going when the next slot comes does not
    /// hold it back: both run. The host's jobs are idempotent deletes, which
    /// is simpler than a flag that skips a slot.
    #[must_use = "dropping the handle ends the work"]
    pub fn register_host_job(
        &self,
        name: &str,
        interval: Duration,
        job: impl Fn() + Send + Sync + 'static,
    ) -> RecurringRun {
        let job = Arc::new(job);
        let timers = Arc::clone(&self.timers);
        self.register(
            name,
            interval,
            Placement::Spread {
                soon_after_start: true,
            },
            move || {
                let job = Arc::clone(&job);
                timers.run_blocking(Box::new(move || job()));
                AfterRun::Again
            },
        )
    }
}

/// A running recurring work. Dropping it ends the work, and a run that is
/// already armed does nothing.
#[must_use = "dropping the handle ends the work"]
pub struct RecurringRun(Arc<Run>);

impl Drop for RecurringRun {
    fn drop(&mut self) {
        self.0.stop();
    }
}

struct Run {
    timers: Arc<dyn Timers>,
    identity: String,
    interval: Duration,
    job: Box<dyn Fn() -> AfterRun + Send + Sync>,
    /// Set when the work ends, so a fire already scheduled does nothing and
    /// does not arm the next one.
    stopped: AtomicBool,
    /// Ends the armed fire, so its task does not sleep out the rest of the
    /// wait. Each fire arms the next and leaves its handle here.
    armed: Mutex<Option<TimerCancel>>,
}

impl Run {
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(armed) = self.lock_armed().take() {
            armed.cancel();
        }
    }

    fn lock_armed(&self) -> std::sync::MutexGuard<'_, Option<TimerCancel>> {
        self.armed.lock().expect("the timer lock is never poisoned")
    }

    /// Runs the job and returns whether the work goes on.
    fn run_job(&self) -> bool {
        !self.stopped.load(Ordering::SeqCst) && (self.job)() == AfterRun::Again
    }

    /// Waits one interval on the monotonic clock, runs, and repeats.
    fn arm_exact(self: &Arc<Self>) {
        let run = Arc::clone(self);
        self.hold(self.timers.after(
            self.interval,
            Box::new(move || {
                if run.run_job() {
                    run.arm_exact();
                }
            }),
        ));
    }

    /// Waits for the wall clock to reach `due`, in hops, runs, and arms the
    /// next slot.
    fn arm_until(self: &Arc<Self>, due: SystemTime) {
        let now = self.timers.wall_now();
        // A wall clock that was set back by more than an interval would keep
        // the work waiting for a time that is far off. The next slot of the
        // new time is never further than one interval away.
        let due = if due
            .duration_since(now)
            .is_ok_and(|wait| wait > self.interval)
        {
            next_run_of(self.interval, &self.identity, now)
        } else {
            due
        };
        let wait = due
            .duration_since(now)
            .unwrap_or(Duration::ZERO)
            .min(LONGEST_HOP);
        let run = Arc::clone(self);
        self.hold(self.timers.after(
            wait,
            Box::new(move || {
                if run.stopped.load(Ordering::SeqCst) {
                    return;
                }
                let now = run.timers.wall_now();
                if now < due {
                    run.arm_until(due);
                } else if run.run_job() {
                    run.arm_until(next_run_of(run.interval, &run.identity, now));
                }
            }),
        ));
    }

    fn hold(&self, handle: TimerCancel) {
        *self.lock_armed() = Some(handle);
        // A stop that came between arming and storing the handle found none
        // to cancel.
        if self.stopped.load(Ordering::SeqCst)
            && let Some(late) = self.lock_armed().take()
        {
            late.cancel();
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
mod manual_time;
#[cfg(any(test, feature = "test-support"))]
pub use manual_time::ManualTime;

#[cfg(test)]
#[path = "recurring_tests.rs"]
mod tests;
