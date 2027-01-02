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
use torchsnap_gadget_services::images::image_pool::{
    DecodeSource, ImagePool, JobProbe, PoolJob, PoolRefused,
};

use super::main_thread::BridgeError;
use crate::ports::PortError;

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
    await_join(cx, torchsnap_base::runtime::spawn(fut))
}

/// Runs `f` on core's blocking pool. Dropping the task drops the result;
/// a job that already started runs to its end, since a thread cannot be
/// interrupted. A job that no thread has taken yet is cancelled and never
/// runs.
pub fn call_blocking<T: Send + 'static>(
    cx: &App,
    f: impl FnOnce() -> T + Send + 'static,
) -> Task<Result<T, BridgeError>> {
    await_join(cx, torchsnap_base::runtime::spawn_blocking(f))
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
#[derive(Debug, Clone, Copy, Default)]
pub enum BlockingPool {
    /// Core's blocking pool, through [`call_blocking`].
    #[default]
    Core,
    /// The shared pool for decoding pictures that a gadget or a website
    /// supplied, through [`call_image_decode`].
    ImageDecode,
    /// Jobs that a runner of the caller's starts. The runner decides where
    /// and when they run, so a test can hold, lose or count them.
    Runner(&'static dyn JobRunner),
}

/// Where a [`JobRunner`] put a job.
pub enum Dispatch {
    /// Nowhere yet: the caller's background executor runs the job as the
    /// one task its caller awaits. GPUI's `Task` cannot be mapped, so a
    /// runner that starts a task of its own forces a second task that
    /// awaits the result, and one more executor turn between the job and
    /// the model that sees its result. A test that steps the executor by
    /// hand needs the single task.
    Inline(Box<dyn FnOnce() + Send>),
    /// On a task of the runner's own. Dropping it cancels a job that has
    /// not started.
    Task(Task<()>),
}

/// Starts the jobs of a [`BlockingPool::Runner`].
///
/// A job carries its own result back to its caller, so a runner only
/// decides where the job runs. A job it drops unrun answers its caller with
/// [`BridgeError::TaskFailed`].
pub trait JobRunner: std::fmt::Debug + Sync {
    /// Places `job`.
    fn dispatch(&self, cx: &App, job: Box<dyn FnOnce() + Send>) -> Dispatch;

    /// The image pool this runner stands for. The jobs of such a runner go
    /// through [`call_image_decode`], the body of the shared pool, and never
    /// through [`dispatch`](Self::dispatch).
    fn image_pool(&self) -> Option<&'static ImagePool> {
        None
    }

    /// Told once per job that is asked of this runner, before it is placed.
    /// A runner that counts the jobs of the one it wraps uses it.
    fn job_asked(&self) {}

    /// See [`BlockingPool::places_freed`]. `None` for a runner that
    /// refuses nothing for want of a place.
    fn places_freed(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        None
    }

    /// See [`BlockingPool::check_overdue`].
    fn check_overdue(&self) {}
}

/// Runs `f` through `runner`, answering with its result.
#[expect(
    clippy::map_err_ignore,
    reason = "a lost job is reported as `TaskFailed`; the end only says whether it panicked or was cancelled"
)]
fn call_on_runner<T: Send + 'static>(
    cx: &App,
    runner: &'static dyn JobRunner,
    source: Option<DecodeSource>,
    f: impl FnOnce() -> T + Send + 'static,
) -> DecodeJob<T> {
    runner.job_asked();
    if let Some(pool) = runner.image_pool() {
        return call_image_decode(cx, pool, source, f);
    }
    let (sender, receiver) = futures::channel::oneshot::channel();
    // A waiter that gave up has dropped the receiver, and the job ran all
    // the same.
    let job: Box<dyn FnOnce() + Send> = Box::new(move || drop(sender.send(f())));
    match runner.dispatch(cx, job) {
        Dispatch::Inline(job) => DecodeJob::untracked(cx.background_executor().spawn(async move {
            job();
            receiver.await.map_err(|_| BridgeError::TaskFailed)
        })),
        Dispatch::Task(started) => {
            DecodeJob::untracked(cx.background_executor().spawn(async move {
                let _started = started;
                receiver.await.map_err(|_| BridgeError::TaskFailed)
            }))
        }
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
            Self::Runner(runner) => call_on_runner(cx, runner, Some(source), f),
            Self::Core => DecodeJob::untracked(call_blocking(cx, f)),
        }
    }

    /// Runs a port call that can fail on the pool. A job that did not
    /// finish (a panic, core shutting down) becomes a [`PortError`] with
    /// `failure` as its sentence, so a model reports the lost job the way
    /// it reports the port's own error.
    pub fn run_port<T: Send + 'static>(
        self,
        cx: &App,
        failure: &'static str,
        work: impl FnOnce() -> Result<T, PortError> + Send + 'static,
    ) -> Task<Result<T, PortError>> {
        let job = self.run(cx, work);
        cx.background_executor().spawn(async move {
            match job.await {
                Ok(result) => result,
                Err(error) => Err(PortError::caused_by(failure, error)),
            }
        })
    }

    /// The counter of the image pool that goes up when room frees, for a
    /// caller whose picture the pool refused
    /// (`ImagePool::places_freed`). `None` for a pool that refuses nothing
    /// for want of a place.
    pub fn places_freed(self) -> Option<tokio::sync::watch::Receiver<u64>> {
        match self {
            Self::ImageDecode => Some(ImagePool::shared().places_freed()),
            Self::Runner(runner) => runner.places_freed(),
            Self::Core => None,
        }
    }

    /// Asks the image pool to judge its running jobs by how long they
    /// have run (`ImagePool::check_overdue`), for a waiter whose deadline
    /// passed. Any other pool has no hung jobs to hand on.
    pub fn check_overdue(self) {
        match self {
            Self::ImageDecode => ImagePool::shared().check_overdue(),
            Self::Runner(runner) => runner.check_overdue(),
            Self::Core => {}
        }
    }

    /// Runs `f` on the pool. Dropping the task cancels a job that still
    /// waits for a thread, as a load nobody waits for needs no run. Work the
    /// user asked for is awaited in a detached task, so that it also runs
    /// when its window closes.
    pub fn run<T: Send + 'static>(
        self,
        cx: &App,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Task<Result<T, BridgeError>> {
        match self {
            Self::Core => call_blocking(cx, f),
            Self::ImageDecode => call_image_decode(cx, ImagePool::shared(), None, f).into_task(),
            Self::Runner(runner) => call_on_runner(cx, runner, None, f).into_task(),
        }
    }
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
