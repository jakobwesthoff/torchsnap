// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running core futures and blocking calls from a model.
//!
//! The work runs on core's tokio runtime; the model awaits a GPUI `Task`
//! for its result and stores it. Dropping that task aborts the tokio
//! task, so a model that goes away takes its calls with it.

use std::future::Future;

use gpui::{App, Task};
use tokio::task::JoinHandle;

use super::main_thread::BridgeError;

/// Aborts the tokio task when the GPUI task awaiting it is dropped.
struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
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

/// Runs `fut` on core's tokio runtime. Dropping the task aborts it.
pub fn call<T: Send + 'static>(
    cx: &App,
    fut: impl Future<Output = T> + Send + 'static,
) -> Task<Result<T, BridgeError>> {
    await_join(cx, torchsnap_core::runtime::spawn(fut))
}

/// Runs `f` on core's blocking pool. Dropping the task drops the result;
/// a job that already started runs to its end, since a thread cannot be
/// interrupted.
pub fn call_blocking<T: Send + 'static>(
    cx: &App,
    f: impl FnOnce() -> T + Send + 'static,
) -> Task<Result<T, BridgeError>> {
    await_join(cx, torchsnap_core::runtime::spawn_blocking(f))
}

/// Where a model runs its blocking port calls. Models keep one, so their
/// tests can run the calls on GPUI's test executor, whose scheduling the
/// test controls, instead of on real threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlockingPool {
    /// Core's blocking pool, through [`call_blocking`].
    #[default]
    Core,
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
    pub fn run<T: Send + 'static>(
        self,
        cx: &App,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Task<Result<T, BridgeError>> {
        match self {
            Self::Core => call_blocking(cx, f),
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

    #[gpui::test]
    async fn a_panicking_job_is_a_failed_task(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let task = cx.update(|cx| call_blocking(cx, || -> u8 { panic!("the job fails") }));
        assert_eq!(task.await, Err(BridgeError::TaskFailed));
    }
}
