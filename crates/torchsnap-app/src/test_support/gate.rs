// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Gate`: a door that a blocking fake waits at until the test opens it.
//!
//! A fake port that stands for a decoder which never returns calls
//! [`Gate::pass`]. The test learns that a call arrived from the receiver
//! of [`Gate::new`] and lets the calls go with [`Gate::open`].

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The longest a call waits when the test never opens the gate, so a
/// forgotten gate ends the test binary instead of hanging it.
pub const GATE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a test waits for a call that starts only once a held call hands
/// its turn on: well below [`GATE_TIMEOUT`], after which the held call would
/// end by itself and let the awaited one through anyway.
pub const HANDOVER_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
    entered: Mutex<Sender<()>>,
}

impl Gate {
    /// A closed gate and the [`Arrivals`] that count the calls that reached
    /// it.
    pub fn new() -> (Arc<Self>, Arrivals) {
        let (entered, arrivals) = channel();
        let gate = Arc::new(Self {
            open: Mutex::new(false),
            changed: Condvar::new(),
            entered: Mutex::new(entered),
        });
        (gate, Arrivals(arrivals))
    }

    /// Reports the call and blocks until the gate is open or
    /// [`GATE_TIMEOUT`] passed.
    pub fn pass(&self) {
        torchsnap_base::best_effort::discard(
            self.entered
                .lock()
                .expect("entered is never held across a panic")
                .send(()),
            "the test may be over",
        );
        let deadline = Instant::now() + GATE_TIMEOUT;
        let mut open = self.open.lock().expect("open is never held across a panic");
        while !*open {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return;
            };
            open = self
                .changed
                .wait_timeout(open, left)
                .expect("open is never held across a panic")
                .0;
        }
    }

    /// Lets every call through, now and later.
    pub fn open(&self) {
        *self.open.lock().expect("open is never held across a panic") = true;
        self.changed.notify_all();
    }
}

/// The calls that reached a [`Gate`].
pub struct Arrivals(Receiver<()>);

impl Arrivals {
    /// Blocks the test thread until `count` more calls reached the gate.
    /// Panics after [`GATE_TIMEOUT`] so a call that never comes ends the test
    /// instead of hanging it.
    pub fn wait(&self, count: usize) {
        self.wait_within(count, GATE_TIMEOUT);
    }

    /// [`wait`](Self::wait) with `limit` per call, such as
    /// [`HANDOVER_TIMEOUT`].
    #[expect(
        clippy::disallowed_methods,
        reason = "the test thread waits for pool threads, which no GPUI executor drives"
    )]
    pub fn wait_within(&self, count: usize, limit: Duration) {
        for _ in 0..count {
            self.0.recv_timeout(limit).expect("a call reaches the gate");
        }
    }
}

/// An image pool of the test's own with every place taken, so that the
/// next job is refused.
pub struct FullImagePool {
    gate: Arc<Gate>,
    held: Vec<torchsnap_gadget_services::images::image_pool::PoolJob<()>>,
    pool: crate::test_support::pools::PrivatePool,
}

impl Default for FullImagePool {
    fn default() -> Self {
        Self::new()
    }
}

impl FullImagePool {
    pub fn new() -> Self {
        Self::holding(torchsnap_gadget_services::images::image_pool::MAX_PENDING)
    }

    /// A pool of two threads that holds `count` jobs: with two, the next
    /// job waits in the queue, and with every place taken it is refused.
    pub fn holding(count: usize) -> Self {
        let pool = crate::test_support::pools::PrivatePool::new(2);
        let (gate, _arrivals) = Gate::new();
        let held = (0..count)
            .map(|_| {
                let gate = gate.clone();
                pool.pool()
                    .spawn(move || gate.pass())
                    .expect("the pool has room")
            })
            .collect();
        Self { gate, held, pool }
    }

    /// Launcher jobs that decode on this pool and run actions on core's.
    pub fn jobs(
        &self,
        port: Arc<dyn crate::ports::launcher::LauncherPort>,
    ) -> crate::services::launcher_jobs::LauncherJobs {
        crate::services::launcher_jobs::LauncherJobs::with_pools(
            port,
            crate::bridge::call::BlockingPool::Core,
            self.pool.blocking(),
        )
    }

    /// [`jobs`](Self::jobs) with a count of the decodes asked of the pool,
    /// the refused ones included.
    pub fn counted_jobs(
        &self,
        port: Arc<dyn crate::ports::launcher::LauncherPort>,
    ) -> (
        crate::services::launcher_jobs::LauncherJobs,
        &'static crate::test_support::pools::Counting,
    ) {
        let decodes = crate::test_support::pools::Counting::leak(self.pool.runner());
        let jobs = crate::services::launcher_jobs::LauncherJobs::with_pools(
            port,
            crate::bridge::call::BlockingPool::Core,
            decodes.blocking(),
        );
        (jobs, decodes)
    }

    /// Ends the held jobs and waits until they are gone.
    pub async fn release(self) {
        self.gate.open();
        for job in self.held {
            job.await.expect("the held job ends");
        }
    }
}
