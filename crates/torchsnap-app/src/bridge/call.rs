// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running core futures and blocking calls from a model.
//!
//! The work runs on core's tokio runtime, or for decoding pictures on the
//! image pool; the model awaits a GPUI `Task` for its result and stores
//! it. Dropping that task aborts the tokio task, so a model that goes
//! away takes its calls with it.

use std::future::Future;

use gpui::{App, Task};
use tokio::task::JoinHandle;
use torchsnap_core::runtime::{DecodeSource, ImagePool, JobProbe, PoolJob, PoolRefused};

use super::main_thread::BridgeError;

/// Aborts the tokio task when the GPUI task awaiting it is dropped.
struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Cancels the pool job when the GPUI task awaiting it is dropped. A job
/// no thread has taken drops its closure and gives its place back.
struct CancelOnDrop<T>(PoolJob<T>);

impl<T> Drop for CancelOnDrop<T> {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[expect(
    clippy::map_err_ignore,
    reason = "a failed task is reported as `TaskFailed`; the join error only says whether it panicked or was cancelled"
)]
fn await_join<T: Send + 'static>(cx: &App, join: JoinHandle<T>) -> Task<Result<T, BridgeError>> {
    let mut guard = AbortOnDrop(join);
    cx.background_executor()
        .spawn(async move { (&mut guard.0).await.map_err(|_| BridgeError::TaskFailed) })
}

#[expect(
    clippy::map_err_ignore,
    reason = "a failed job is reported as `TaskFailed`; the end only says whether it panicked or was cancelled"
)]
fn await_pool_job<T: Send + 'static>(cx: &App, job: PoolJob<T>) -> DecodeJob<T> {
    let probe = Some(job.probe());
    let mut guard = CancelOnDrop(job);
    let task = cx
        .background_executor()
        .spawn(async move { (&mut guard.0).await.map_err(|_| BridgeError::TaskFailed) });
    DecodeJob { task, probe }
}

/// A decode job and what a waiter that gave up needs to know about it:
/// whether a thread had taken it. Dropping it cancels a job no thread has
/// taken.
pub struct DecodeJob<T> {
    task: Task<Result<T, BridgeError>>,
    probe: Option<JobProbe>,
}

impl<T> DecodeJob<T> {
    /// A job that runs elsewhere than on the image pool and cannot tell
    /// whether it started.
    fn untracked(task: Task<Result<T, BridgeError>>) -> Self {
        Self { task, probe: None }
    }

    /// A job built from a task and a probe, for a test that controls when
    /// the task answers.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_parts(task: Task<Result<T, BridgeError>>, probe: Option<JobProbe>) -> Self {
        Self { task, probe }
    }

    /// What the pool knows of the job; none for a job that is not on the
    /// image pool.
    pub fn probe(&self) -> Option<JobProbe> {
        self.probe.clone()
    }

    /// The task alone, for a waiter that does not care.
    pub fn into_task(self) -> Task<Result<T, BridgeError>> {
        self.task
    }

    /// The task and the probe, to wait on the task and ask the probe
    /// afterwards.
    pub fn into_parts(self) -> (Task<Result<T, BridgeError>>, Option<JobProbe>) {
        (self.task, self.probe)
    }
}

/// Runs `fut` on core's tokio runtime. Dropping the task aborts it.
pub fn call<T: Send + 'static>(
    cx: &App,
    fut: impl Future<Output = T> + Send + 'static,
) -> Task<Result<T, BridgeError>> {
    await_join(cx, torchsnap_core::runtime::spawn(fut))
}

/// Runs `f` on core's blocking pool. Dropping the task drops the result;
/// a job that already started runs to its end, since a thread cannot be
/// interrupted. A job that no thread has taken yet is cancelled and never
/// runs.
pub fn call_blocking<T: Send + 'static>(
    cx: &App,
    f: impl FnOnce() -> T + Send + 'static,
) -> Task<Result<T, BridgeError>> {
    await_join(cx, torchsnap_core::runtime::spawn_blocking(f))
}

/// Runs `f` on `pool`, the pool for decoding pictures that a gadget or a
/// website supplied, in the share of `source` (a share of its own for
/// `None`). The pool runs a few jobs at once and holds a bounded number,
/// per source and in all, so a task whose job the pool refuses answers
/// `Err(BridgeError::PoolFull)` at once. Dropping the task cancels a job no
/// thread has taken yet, which drops what it captured.
pub fn call_image_decode<T: Send + 'static>(
    cx: &App,
    pool: &'static ImagePool,
    source: Option<DecodeSource>,
    f: impl FnOnce() -> T + Send + 'static,
) -> DecodeJob<T> {
    let job = match source {
        Some(source) => pool.spawn_for(source, f),
        None => pool.spawn(f),
    };
    match job {
        Ok(job) => await_pool_job(cx, job),
        Err(PoolRefused) => DecodeJob::untracked(
            cx.background_executor()
                .spawn(async { Err(BridgeError::PoolFull) }),
        ),
    }
}

/// Where a model runs its blocking port calls. Models keep one, so their
/// tests can run the calls on GPUI's test executor, whose scheduling the
/// test controls, instead of on real threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlockingPool {
    /// Core's blocking pool, through [`call_blocking`].
    #[default]
    Core,
    /// The shared pool for decoding pictures that a gadget or a website
    /// supplied, through [`call_image_decode`].
    ImageDecode,
    /// A pool of the test's own, so a test that hangs its threads
    /// disturbs no other test.
    #[cfg(any(test, feature = "test-support"))]
    ImageDecodeOn(PrivatePool),
    /// GPUI's background executor: deterministic under `#[gpui::test]`.
    #[cfg(any(test, feature = "test-support"))]
    TestExecutor,
    /// A pool that loses every job: `run` answers
    /// `Err(BridgeError::TaskFailed)` at once and never runs the job, so a
    /// test reaches a model's branch for a job that did not finish
    /// without a thread or a panic.
    #[cfg(any(test, feature = "test-support"))]
    Failing,
    /// A pool that keeps every job until [`run_deferred_jobs`] runs it, and
    /// runs it even when its task was dropped meanwhile, as core's pool
    /// does with a job that no thread has taken yet. A test uses it to
    /// run a job after the code that started it moved on.
    #[cfg(any(test, feature = "test-support"))]
    Deferred,
}

/// A leaked [`ImagePool`] that a test owns.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Copy)]
pub struct PrivatePool(&'static ImagePool);

#[cfg(any(test, feature = "test-support"))]
impl PrivatePool {
    /// Blocks the test thread until the pool holds no job, so every job
    /// that was queued has run or been cancelled. Panics after thirty
    /// seconds.
    pub fn wait_idle(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while self.0.pending() > 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "the pool still holds {} jobs",
                self.0.pending()
            );
            std::thread::yield_now();
        }
    }

    /// The pool itself, to put jobs on it directly.
    pub fn pool(&self) -> &'static ImagePool {
        self.0
    }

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
        let clock = ManualClock(std::sync::Arc::new(std::sync::Mutex::new(
            std::time::Instant::now(),
        )));
        let read = clock.clone();
        let pool = ImagePool::new(threads)
            .with_start_grace(std::time::Duration::ZERO)
            .with_clock(std::sync::Arc::new(move || read.now()));
        (Self::from_pool(pool), clock)
    }

    fn from_pool(pool: ImagePool) -> Self {
        Self(Box::leak(Box::new(pool)))
    }
}

/// The time of a [`PrivatePool::on_manual_clock`] pool.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone)]
pub struct ManualClock(std::sync::Arc<std::sync::Mutex<std::time::Instant>>);

#[cfg(any(test, feature = "test-support"))]
impl ManualClock {
    pub fn advance(&self, by: std::time::Duration) {
        *self.0.lock().expect("no panic holds the clock") += by;
    }

    fn now(&self) -> std::time::Instant {
        *self.0.lock().expect("no panic holds the clock")
    }
}

#[cfg(any(test, feature = "test-support"))]
impl PartialEq for PrivatePool {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Eq for PrivatePool {}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static DEFERRED_JOBS: std::cell::RefCell<Vec<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs, on the calling thread, the jobs the [`BlockingPool::Deferred`]
/// pool holds.
#[cfg(any(test, feature = "test-support"))]
pub fn run_deferred_jobs() {
    let jobs = DEFERRED_JOBS.with(|jobs| std::mem::take(&mut *jobs.borrow_mut()));
    for job in jobs {
        job();
    }
}

impl BlockingPool {
    /// Runs `f` like [`run`](Self::run), in the image pool's share of
    /// `source` where the pool is the image pool, and keeps what a waiter
    /// needs to tell a job that hangs from one that waited in the queue.
    pub fn run_decode<T: Send + 'static>(
        self,
        cx: &App,
        source: DecodeSource,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> DecodeJob<T> {
        match self {
            Self::ImageDecode => call_image_decode(cx, ImagePool::shared(), Some(source), f),
            #[cfg(any(test, feature = "test-support"))]
            Self::ImageDecodeOn(PrivatePool(pool)) => call_image_decode(cx, pool, Some(source), f),
            other => DecodeJob::untracked(other.run(cx, f)),
        }
    }

    /// The counter of the image pool that goes up when room frees, for a
    /// caller whose picture the pool refused
    /// (`ImagePool::places_freed`). `None` for a pool that refuses nothing
    /// for want of a place.
    pub fn places_freed(self) -> Option<tokio::sync::watch::Receiver<u64>> {
        match self {
            Self::ImageDecode => Some(ImagePool::shared().places_freed()),
            #[cfg(any(test, feature = "test-support"))]
            Self::ImageDecodeOn(PrivatePool(pool)) => Some(pool.places_freed()),
            _ => None,
        }
    }

    /// Asks the image pool to judge its running jobs by how long they
    /// have run (`ImagePool::check_overdue`), for a waiter whose deadline
    /// passed. Any other pool has no hung jobs to hand on.
    pub fn check_overdue(self) {
        match self {
            Self::ImageDecode => ImagePool::shared().check_overdue(),
            #[cfg(any(test, feature = "test-support"))]
            Self::ImageDecodeOn(PrivatePool(pool)) => pool.check_overdue(),
            _ => {}
        }
    }

    pub fn run<T: Send + 'static>(
        self,
        cx: &App,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Task<Result<T, BridgeError>> {
        match self {
            Self::Core => call_blocking(cx, f),
            Self::ImageDecode => call_image_decode(cx, ImagePool::shared(), None, f).into_task(),
            #[cfg(any(test, feature = "test-support"))]
            Self::ImageDecodeOn(PrivatePool(pool)) => {
                call_image_decode(cx, pool, None, f).into_task()
            }
            #[cfg(any(test, feature = "test-support"))]
            Self::TestExecutor => cx.background_executor().spawn(async move { Ok(f()) }),
            #[cfg(any(test, feature = "test-support"))]
            Self::Deferred => {
                let (sender, receiver) = futures::channel::oneshot::channel();
                DEFERRED_JOBS.with(|jobs| {
                    jobs.borrow_mut().push(Box::new(move || {
                        // A dropped task has no receiver; the job ran
                        // all the same.
                        drop(sender.send(f()));
                    }));
                });
                cx.background_executor().spawn(async move {
                    match receiver.await {
                        Ok(output) => Ok(output),
                        Err(futures::channel::oneshot::Canceled) => Err(BridgeError::TaskFailed),
                    }
                })
            }
            #[cfg(any(test, feature = "test-support"))]
            Self::Failing => {
                drop(f);
                cx.background_executor()
                    .spawn(async { Err(BridgeError::TaskFailed) })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use tokio::sync::oneshot;

    use super::*;
    use crate::test_support::gate::Gate;

    #[gpui::test]
    async fn call_returns_the_futures_output(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let task = cx.update(|cx| call(cx, async { 6 * 7 }));
        assert_eq!(task.await, Ok(42));
    }

    #[gpui::test]
    async fn call_blocking_returns_the_closures_output(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let task = cx.update(|cx| call_blocking(cx, || "done"));
        assert_eq!(task.await, Ok("done"));
    }

    #[gpui::test]
    async fn dropping_the_task_aborts_the_core_future(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (started_tx, started) = oneshot::channel::<()>();
        let (guard, dropped) = oneshot::channel::<()>();
        let task = cx.update(|cx| {
            call(cx, async move {
                // Held until the future is dropped; never sent.
                let _guard = guard;
                torchsnap_core::best_effort::discard(
                    started_tx.send(()),
                    "the receiver may be gone",
                );
                std::future::pending::<()>().await;
            })
        });
        started.await.expect("the future started");
        drop(task);
        assert!(dropped.await.is_err(), "the future was dropped");
    }

    #[gpui::test]
    async fn the_failing_pool_loses_the_job_without_running_it(cx: &mut TestAppContext) {
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = ran.clone();
        let task = cx.update(|cx| {
            BlockingPool::Failing.run(cx, move || {
                flag.store(true, std::sync::atomic::Ordering::SeqCst)
            })
        });
        assert_eq!(task.await, Err(BridgeError::TaskFailed));
        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// The models call the check on whatever pool they decode on. On a
    /// pool without image jobs it does nothing, and on the shared image
    /// pool it judges no job of this test.
    #[test]
    fn a_check_of_a_pool_without_hung_image_jobs_does_nothing() {
        for pool in [
            BlockingPool::Core,
            BlockingPool::ImageDecode,
            BlockingPool::TestExecutor,
            BlockingPool::Failing,
            BlockingPool::Deferred,
        ] {
            pool.check_overdue();
        }
        let (private, _clock) = PrivatePool::on_manual_clock(1);
        BlockingPool::ImageDecodeOn(private).check_overdue();
        assert_eq!(private.pool().pending(), 0);
    }

    /// Only the image pools free places a refused picture waits for.
    #[gpui::test]
    async fn only_the_image_pools_tell_when_a_place_frees(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        assert!(BlockingPool::ImageDecode.places_freed().is_some());
        for pool in [
            BlockingPool::Core,
            BlockingPool::TestExecutor,
            BlockingPool::Failing,
            BlockingPool::Deferred,
        ] {
            assert!(pool.places_freed().is_none());
        }

        let private = PrivatePool::new(1);
        let mut freed = BlockingPool::ImageDecodeOn(private)
            .places_freed()
            .expect("a private image pool tells");
        freed.borrow_and_update();
        let job = private.pool().spawn(|| ()).expect("the pool has room");
        job.await.expect("the job ends");
        assert!(freed.has_changed().expect("the pool lives"));
    }

    #[gpui::test]
    async fn a_panicking_job_is_a_failed_task(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let task = cx.update(|cx| call_blocking(cx, || -> u8 { panic!("the job fails") }));
        assert_eq!(task.await, Err(BridgeError::TaskFailed));
    }

    #[gpui::test]
    async fn call_image_decode_runs_on_the_image_pool(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let task = cx.update(|cx| {
            call_image_decode(cx, ImagePool::shared(), None, || {
                std::thread::current().name().map(str::to_owned)
            })
            .into_task()
        });
        assert_eq!(
            task.await,
            Ok(Some(
                torchsnap_core::runtime::IMAGE_DECODE_THREAD.to_owned()
            ))
        );
    }

    #[gpui::test]
    async fn the_image_decode_pool_runs_a_plain_job_on_the_image_pool(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let task = cx.update(|cx| {
            BlockingPool::ImageDecode.run(cx, || std::thread::current().name().map(str::to_owned))
        });
        assert_eq!(
            task.await,
            Ok(Some(
                torchsnap_core::runtime::IMAGE_DECODE_THREAD.to_owned()
            ))
        );
    }

    #[gpui::test]
    async fn a_full_image_pool_answers_pool_full_at_once(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let private = PrivatePool::new(2);
        let (hold, _arrivals) = Gate::new();
        let held: Vec<_> = (0..torchsnap_core::runtime::MAX_PENDING)
            .map(|_| {
                let hold = hold.clone();
                private
                    .pool()
                    .spawn(move || hold.pass())
                    .expect("the pool has room")
            })
            .collect();

        let task = cx.update(|cx| BlockingPool::ImageDecodeOn(private).run(cx, || ()));

        let answer = task.await;
        hold.open();
        for job in held {
            job.await.expect("the held job ends");
        }
        assert_eq!(answer, Err(BridgeError::PoolFull));
    }

    #[gpui::test]
    async fn dropping_the_task_of_a_queued_image_decode_never_runs_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let private = PrivatePool::new(2);
        let (hold, arrivals) = Gate::new();
        let held: Vec<_> = (0..2)
            .map(|_| {
                let hold = hold.clone();
                private
                    .pool()
                    .spawn(move || hold.pass())
                    .expect("the pool has room")
            })
            .collect();
        arrivals.wait(2);
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = ran.clone();
        let queued = cx.update(|cx| {
            BlockingPool::ImageDecodeOn(private).run(cx, move || {
                flag.store(true, std::sync::atomic::Ordering::SeqCst)
            })
        });

        drop(queued);
        // A dropped GPUI task releases its future when the executor next
        // runs, and that is what aborts the pool job.
        cx.run_until_parked();
        hold.open();
        for job in held {
            job.await.expect("the held job ends");
        }
        // No job is left in the pool: a queued one that was not cancelled has run.
        private.wait_idle();

        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
    }
}
