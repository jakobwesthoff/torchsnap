// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pools that tests hand to models: [`JobRunner`]s that run, hold,
//! lose or count the jobs of a [`BlockingPool`].
//!
//! `BlockingPool::TEST_EXECUTOR`, `FAILING` and `DEFERRED` stand for the
//! three runners that need no state of the test's. A pool of the test's own
//! is a [`PrivatePool`], whose [`blocking`](PrivatePool::blocking) is the
//! `BlockingPool` that runs on it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::App;
use torchsnap_gadget_services::images::image_pool::ImagePool;

use crate::bridge::call::{BlockingPool, Dispatch, JobRunner};

impl BlockingPool {
    /// GPUI's background executor: deterministic under `#[gpui::test]`.
    pub const TEST_EXECUTOR: Self = Self::Runner(&TestExecutor);

    /// A pool that loses every job: `run` answers
    /// `Err(BridgeError::TaskFailed)` and never runs the job, so a test
    /// reaches a model's branch for a job that did not finish without a
    /// thread or a panic.
    pub const FAILING: Self = Self::Runner(&Failing);

    /// A pool that keeps every job until [`run_deferred_jobs`] runs it, and
    /// runs it even when its task was dropped meanwhile. Core's pool and the
    /// image pool drop such a job, which a [`PrivatePool`] shows. A test uses
    /// it to run a job after the code that started it moved on.
    pub const DEFERRED: Self = Self::Runner(&Deferred);
}

impl crate::services::app_pool::AppPool {
    /// The app's calls run on GPUI's test executor.
    pub fn test_executor() -> Self {
        Self(BlockingPool::TEST_EXECUTOR)
    }

    /// The app's calls wait until [`run_deferred_jobs`].
    pub fn deferred() -> Self {
        Self(BlockingPool::DEFERRED)
    }

    /// The app's calls are all lost.
    pub fn failing() -> Self {
        Self(BlockingPool::FAILING)
    }
}

// =========================================================
// Runners without state
// =========================================================

/// Runs every job on GPUI's background executor.
#[derive(Debug)]
pub struct TestExecutor;

impl JobRunner for TestExecutor {
    fn dispatch(&self, _cx: &App, job: Box<dyn FnOnce() + Send>) -> Dispatch {
        Dispatch::Inline(job)
    }
}

#[derive(Debug)]
struct Failing;

impl JobRunner for Failing {
    fn dispatch(&self, _cx: &App, job: Box<dyn FnOnce() + Send>) -> Dispatch {
        drop(job);
        Dispatch::Task(gpui::Task::ready(()))
    }
}

thread_local! {
    static DEFERRED_JOBS: std::cell::RefCell<Vec<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Debug)]
struct Deferred;

impl JobRunner for Deferred {
    fn dispatch(&self, _cx: &App, job: Box<dyn FnOnce() + Send>) -> Dispatch {
        DEFERRED_JOBS.with(|jobs| jobs.borrow_mut().push(job));
        Dispatch::Task(gpui::Task::ready(()))
    }
}

/// Runs, on the calling thread, the jobs the [`BlockingPool::DEFERRED`]
/// pool holds.
pub fn run_deferred_jobs() {
    let jobs = DEFERRED_JOBS.with(|jobs| std::mem::take(&mut *jobs.borrow_mut()));
    for job in jobs {
        job();
    }
}

// =========================================================
// Image pools of the test's own
// =========================================================

/// A leaked [`ImagePool`] that a test owns, so a test that hangs its
/// threads disturbs no other test.
#[derive(Debug, Clone, Copy)]
pub struct PrivatePool(&'static PoolRunner);

/// The runner of an image pool: its jobs go through [`call_image_decode`]
/// like those of the shared pool.
///
/// [`call_image_decode`]: crate::bridge::call::call_image_decode
#[derive(Debug)]
pub struct PoolRunner(&'static ImagePool);

impl JobRunner for PoolRunner {
    #[expect(
        clippy::unreachable,
        reason = "an image pool answers through `image_pool`, so nothing is dispatched to it"
    )]
    fn dispatch(&self, _cx: &App, _job: Box<dyn FnOnce() + Send>) -> Dispatch {
        unreachable!("the jobs of an image pool go through its image_pool")
    }

    fn image_pool(&self) -> Option<&'static ImagePool> {
        Some(self.0)
    }

    fn places_freed(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        Some(self.0.places_freed())
    }

    fn check_overdue(&self) {
        self.0.check_overdue();
    }
}

impl PrivatePool {
    /// A new pool of `threads` threads that lives to the end of the process
    /// and counts a job as hanging as soon as it runs.
    pub fn new(threads: usize) -> Self {
        Self::with_start_grace(threads, std::time::Duration::ZERO)
    }

    /// A new pool whose jobs count as hanging after `grace`.
    pub fn with_start_grace(threads: usize, grace: std::time::Duration) -> Self {
        Self::from_pool(ImagePool::new(threads).with_start_grace(grace))
    }

    /// A new pool of `threads` threads whose clock the test moves by hand,
    /// and whose jobs count as hanging for a waiter as soon as they run.
    pub fn on_manual_clock(threads: usize) -> (Self, ManualClock) {
        let clock = ManualClock(Arc::new(std::sync::Mutex::new(std::time::Instant::now())));
        let read = clock.clone();
        let pool = ImagePool::new(threads)
            .with_start_grace(std::time::Duration::ZERO)
            .with_clock(Arc::new(move || read.now()));
        (Self::from_pool(pool), clock)
    }

    fn from_pool(pool: ImagePool) -> Self {
        let pool: &'static ImagePool = Box::leak(Box::new(pool));
        Self(Box::leak(Box::new(PoolRunner(pool))))
    }

    /// The `BlockingPool` that runs its jobs on this pool.
    pub fn blocking(&self) -> BlockingPool {
        BlockingPool::Runner(self.0)
    }

    /// The pool as a runner, for a [`Counting`] to wrap.
    pub fn runner(&self) -> &'static dyn JobRunner {
        self.0
    }

    /// Blocks the test thread until the pool holds no job, so every job
    /// that was queued has run or been cancelled. Panics after thirty
    /// seconds.
    pub fn wait_idle(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while self.pool().pending() > 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "the pool still holds {} jobs",
                self.pool().pending()
            );
            std::thread::yield_now();
        }
    }

    /// The pool itself, to put jobs on it directly.
    pub fn pool(&self) -> &'static ImagePool {
        self.0.0
    }
}

/// The time of a [`PrivatePool::on_manual_clock`] pool.
#[derive(Clone)]
pub struct ManualClock(Arc<std::sync::Mutex<std::time::Instant>>);

impl ManualClock {
    pub fn advance(&self, by: std::time::Duration) {
        *self.0.lock().expect("no panic holds the clock") += by;
    }

    fn now(&self) -> std::time::Instant {
        *self.0.lock().expect("no panic holds the clock")
    }
}

// =========================================================
// Counting
// =========================================================

/// Launcher jobs that run on the test executor, with a count of the decodes
/// asked of their pool.
pub fn counted_executor_jobs(
    port: Arc<dyn crate::ports::launcher::LauncherPort>,
) -> (
    crate::services::launcher_jobs::LauncherJobs,
    &'static Counting,
) {
    let decodes = Counting::leak(&TestExecutor);
    let jobs = crate::services::launcher_jobs::LauncherJobs::with_pools(
        port,
        BlockingPool::TEST_EXECUTOR,
        decodes.blocking(),
    );
    (jobs, decodes)
}

/// A runner that counts the jobs put on it and hands them on to the runner
/// it wraps. A job the pool inside refuses counts as well, as the attempt is
/// what a caller makes.
#[derive(Debug)]
pub struct Counting {
    inner: &'static dyn JobRunner,
    dispatched: AtomicUsize,
}

impl Counting {
    /// A counter around `inner`, leaked so a [`BlockingPool`] can hold it.
    pub fn leak(inner: &'static dyn JobRunner) -> &'static Self {
        Box::leak(Box::new(Self {
            inner,
            dispatched: AtomicUsize::new(0),
        }))
    }

    /// How many jobs were put on the runner.
    pub fn dispatched(&self) -> usize {
        self.dispatched.load(Ordering::SeqCst)
    }

    /// The `BlockingPool` that runs its jobs through this counter.
    pub fn blocking(&'static self) -> BlockingPool {
        BlockingPool::Runner(self)
    }
}

impl JobRunner for Counting {
    fn dispatch(&self, cx: &App, job: Box<dyn FnOnce() + Send>) -> Dispatch {
        self.inner.dispatch(cx, job)
    }

    fn image_pool(&self) -> Option<&'static ImagePool> {
        self.inner.image_pool()
    }

    fn job_asked(&self) {
        self.dispatched.fetch_add(1, Ordering::SeqCst);
        self.inner.job_asked();
    }

    fn places_freed(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        self.inner.places_freed()
    }

    fn check_overdue(&self) {
        self.inner.check_overdue();
    }
}
