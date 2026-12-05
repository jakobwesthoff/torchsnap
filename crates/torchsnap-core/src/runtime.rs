// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Process-wide tokio runtime handle
//
// Host code reaches the async runtime from places that have no
// runtime context: synchronous constructors, the main thread, plain
// threads. A handle installed once per process serves all of them,
// so no constructor has to carry one.
//
// A binary that owns a runtime installs its handle with `init`. When
// none was installed, the first use builds a default multi-thread
// runtime, which is what tests and tools without a runtime of their
// own get.
// =========================================================

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::runtime::{Builder, Handle, Runtime};
use tokio::task::JoinHandle;

/// The thread name the app gives the workers and the blocking pool of the
/// runtime it installs with [`init`].
pub const APP_RUNTIME_THREAD: &str = "torchsnap-core";

/// The thread name of the workers of the runtime that [`handle`] starts
/// when none was installed.
pub const DEFAULT_RUNTIME_THREAD: &str = "torchsnap-default-runtime";

/// Whether a thread of this name belongs to one of the runtimes or the
/// image pool.
/// Tokio catches the panics of the tasks on these threads, so the panic
/// hook treats them as recovered.
pub fn is_runtime_thread(name: Option<&str>) -> bool {
    matches!(
        name,
        Some(APP_RUNTIME_THREAD | DEFAULT_RUNTIME_THREAD | IMAGE_DECODE_THREAD)
    )
}

static INSTALLED: OnceLock<Handle> = OnceLock::new();
static DEFAULT: OnceLock<Runtime> = OnceLock::new();

/// Install the runtime every later call of this module uses. Only the
/// first call has an effect, and it has to come before the first use,
/// since a use without an installed handle starts the default runtime.
pub fn init(handle: Handle) {
    crate::best_effort::discard(INSTALLED.set(handle), "only the first value is kept");
}

/// The installed handle, or the default runtime's.
pub fn handle() -> Handle {
    if let Some(handle) = INSTALLED.get() {
        return handle.clone();
    }
    DEFAULT
        .get_or_init(|| {
            Builder::new_multi_thread()
                .enable_all()
                .thread_name(DEFAULT_RUNTIME_THREAD)
                .build()
                .expect("a default tokio runtime can be built")
        })
        .handle()
        .clone()
}

/// Spawn a future on the runtime. A panic of the task is caught by tokio and
/// counts as recovered for the panic hook.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle().spawn(recovering_future(future))
}

/// `future`, each poll of which runs inside a recovery scope. Tokio catches
/// the panic of a task, so the panic hook must count it as recovered; a
/// destructor that panics while the task's panic unwinds ends the process,
/// which only the scope can tell from the thread's name (see
/// [`crate::panics`]).
async fn recovering_future<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| crate::panics::recovering(|| future.as_mut().poll(cx))).await
}

/// Run blocking work on the runtime's blocking pool.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    handle().spawn_blocking(move || crate::panics::recovering(work))
}

// =========================================================
// The image pool
//
// Pictures that a gadget or a website supplied are decoded by code
// that can run for a very long time on a hostile input, and a thread
// cannot be interrupted. Their jobs run on a pool of their own, so a
// decode that never ends holds one of its few threads and no thread
// that a gadget call needs.
// =========================================================

/// The thread name of the image pool.
pub const IMAGE_DECODE_THREAD: &str = "torchsnap-image-decode";

/// The thread count of [`ImagePool::shared`].
pub const IMAGE_DECODE_THREADS: usize = 2;

/// The stack of each decode thread.
const IMAGE_DECODE_STACK_BYTES: usize = 8 * 1024 * 1024;

/// How many jobs a pool holds, running and queued, before it refuses
/// more.
pub const MAX_PENDING: usize = 64;

/// The pool refused a job: it already holds [`MAX_PENDING`] of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolRefused;

/// How long a job must have run when its waiter gives up before the pool
/// counts it as hanging. A job that a thread took a moment before the
/// waiter's deadline is not told from a slow one, and counting it as
/// hanging would fail a good picture for good.
pub const START_GRACE: Duration = Duration::from_secs(2);

/// Why a blocking run on an [`ImagePool`] gave no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageDecodeError {
    /// The job did not finish in time. `hung` tells whether it had been
    /// running for at least the pool's grace: such a job hangs on its
    /// input, while one that waited in the queue, or only just started,
    /// may be fine.
    TimedOut { hung: bool },
    /// The pool was full.
    Refused,
    /// The job panicked or was lost.
    Failed,
}

/// Why an awaited [`PoolJob`] gave no output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobEnd {
    Panicked,
    /// The job was cancelled before a thread took it.
    Cancelled,
}

/// A pool of a few threads for decoding pictures from untrusted sources.
///
/// It is a tokio runtime of its own that nobody drives. Only its blocking
/// pool is used, and `max_blocking_threads` bounds the threads, so the
/// pool has no worker thread besides them. A job runs inside the entered
/// context of that runtime: it must not call `tokio::spawn` or use timers
/// or I/O of its own, since nothing would ever poll them. Core work goes
/// through [`spawn`] and [`block_on`], which use the installed handle and
/// work inside a job.
///
/// The pool holds at most [`MAX_PENDING`] jobs, running and queued, and
/// refuses more at once. Cancelling a job that no thread has taken drops
/// its closure and gives its place back at once. What stays in tokio's
/// queue is an empty shell that holds a handle to the job's cell, until a
/// thread pops and drops it. A shell does not count against the places, so
/// shells pile up as fast as cancelled jobs are replaced by new submits,
/// and each submit needs a free place at that moment. A job that never ends
/// keeps its thread and its place until the process restarts.
#[derive(Debug)]
pub struct ImagePool {
    runtime: Runtime,
    pending: Arc<AtomicUsize>,
    grace: Duration,
}

/// One place in the pool's count, given back when it is dropped.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Where a job stands. The closure and the place in the pool's count stay
/// here until a thread takes them or the job is cancelled, so cancelling
/// drops the closure's captures at once and not when a thread would have
/// taken the job.
enum Stage<F> {
    Queued(F, Slot),
    Running(Instant),
    Finished,
    Cancelled,
}

struct Cell<F> {
    stage: Mutex<Stage<F>>,
    grace: Duration,
}

/// What a job's holders can do with it, whatever its closure type.
trait Control: Send + Sync {
    /// Cancels a job no thread has taken; reports whether a thread had
    /// taken it.
    fn cancel(&self) -> bool;
    /// Whether the job has been running for at least the grace.
    fn hung(&self) -> bool;
    fn finished(&self) -> bool;
}

impl<F: Send> Cell<F> {
    fn stage(&self) -> std::sync::MutexGuard<'_, Stage<F>> {
        // The lock is held for a swap of the stage and never across the
        // closure.
        self.stage.lock().expect("stage lock is not poisoned")
    }

    /// Takes the closure for running; `None` when the job was cancelled.
    fn start(&self) -> Option<(F, Slot)> {
        let mut stage = self.stage();
        match std::mem::replace(&mut *stage, Stage::Running(Instant::now())) {
            Stage::Queued(work, slot) => Some((work, slot)),
            Stage::Cancelled => {
                *stage = Stage::Cancelled;
                None
            }
            other @ (Stage::Running(_) | Stage::Finished) => {
                *stage = other;
                None
            }
        }
    }

    fn finish(&self) {
        let mut stage = self.stage();
        if matches!(*stage, Stage::Running(_)) {
            *stage = Stage::Finished;
        }
    }
}

/// Marks the job finished when the runner leaves, also by a panic.
struct FinishOnDrop<'a, F: Send>(&'a Cell<F>);

impl<F: Send> Drop for FinishOnDrop<'_, F> {
    fn drop(&mut self) {
        self.0.finish();
    }
}

impl<F: Send> Control for Cell<F> {
    fn cancel(&self) -> bool {
        let dropped = {
            let mut stage = self.stage();
            match std::mem::replace(&mut *stage, Stage::Cancelled) {
                Stage::Queued(work, slot) => Some((work, slot)),
                other @ (Stage::Running(_) | Stage::Finished) => {
                    *stage = other;
                    return true;
                }
                Stage::Cancelled => None,
            }
        };
        // The captures are dropped outside the lock.
        drop(dropped);
        false
    }

    fn hung(&self) -> bool {
        matches!(*self.stage(), Stage::Running(since) if since.elapsed() >= self.grace)
    }

    fn finished(&self) -> bool {
        matches!(*self.stage(), Stage::Finished)
    }
}

/// Tells how far a [`PoolJob`] has come.
#[derive(Clone)]
pub struct JobProbe(Arc<dyn Control>);

impl JobProbe {
    /// Whether a thread has been running the job for at least the pool's
    /// grace. A job that finished, waited in the queue or started a
    /// moment ago is not hanging.
    pub fn hung(&self) -> bool {
        self.0.hung()
    }

    /// Whether the job ran to its end.
    pub fn finished(&self) -> bool {
        self.0.finished()
    }
}

/// A job on an [`ImagePool`]. Awaiting it gives the closure's output.
pub struct PoolJob<R> {
    handle: JoinHandle<Option<R>>,
    control: Arc<dyn Control>,
}

impl<R> PoolJob<R> {
    /// Cancels the job. One that no thread has taken never runs and drops
    /// its closure at once. Returns whether a thread had taken it, in which
    /// case it runs on.
    pub fn cancel(&self) -> bool {
        let started = self.control.cancel();
        self.handle.abort();
        started
    }

    pub fn probe(&self) -> JobProbe {
        JobProbe(Arc::clone(&self.control))
    }
}

impl<R> Future for PoolJob<R> {
    type Output = Result<R, JobEnd>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        std::pin::Pin::new(&mut self.handle)
            .poll(cx)
            .map(|joined| match joined {
                Ok(Some(output)) => Ok(output),
                Ok(None) => Err(JobEnd::Cancelled),
                Err(error) if error.is_panic() => Err(JobEnd::Panicked),
                Err(_cancelled) => Err(JobEnd::Cancelled),
            })
    }
}

impl ImagePool {
    /// A pool of `threads` threads.
    pub fn new(threads: usize) -> Self {
        Self {
            // A stack overflow aborts the process and no panic scope
            // catches it, so the decode threads get more than tokio's
            // default 2 MiB for deeply nested input.
            runtime: Builder::new_current_thread()
                .max_blocking_threads(threads)
                .thread_stack_size(IMAGE_DECODE_STACK_BYTES)
                .thread_name(IMAGE_DECODE_THREAD)
                .build()
                .expect("a current-thread runtime can be built"),
            pending: Arc::new(AtomicUsize::new(0)),
            grace: START_GRACE,
        }
    }

    /// The pool with `grace` in place of [`START_GRACE`].
    #[must_use]
    pub fn with_start_grace(mut self, grace: Duration) -> Self {
        self.grace = grace;
        self
    }

    /// The pool of the whole process, [`IMAGE_DECODE_THREADS`] threads.
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<ImagePool> = OnceLock::new();
        SHARED.get_or_init(|| Self::new(IMAGE_DECODE_THREADS))
    }

    /// How many jobs the pool holds, running and queued.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    /// Queues `work`. A panic of the job is caught by tokio and counts as
    /// recovered for the panic hook.
    pub fn spawn<F, R>(&self, work: F) -> Result<PoolJob<R>, PoolRefused>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.pending
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |pending| {
                (pending < MAX_PENDING).then_some(pending + 1)
            })
            .map_err(|_full| PoolRefused)?;
        let slot = Slot(Arc::clone(&self.pending));
        let cell = Arc::new(Cell {
            stage: Mutex::new(Stage::Queued(work, slot)),
            grace: self.grace,
        });
        let runner = Arc::clone(&cell);
        let handle = self.runtime.handle().spawn_blocking(move || {
            let (work, _slot) = runner.start()?;
            let _finish = FinishOnDrop(&runner);
            Some(crate::panics::recovering(work))
        });
        Ok(PoolJob {
            handle,
            control: cell,
        })
    }

    /// Runs `work` and waits for its output from synchronous code, for at
    /// most `timeout`. The wait includes the time in the queue. After a
    /// timeout the job is cancelled: one that no thread has taken never
    /// runs, one that runs keeps its thread.
    pub fn run_blocking<F, R>(&self, work: F, timeout: Duration) -> Result<R, ImageDecodeError>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.run_blocking_with(work, |receiver, _probe| receiver.recv_timeout(timeout))
    }

    /// [`run_blocking`](Self::run_blocking) with the wait in the caller's
    /// hands: `wait` blocks on the receiver and answers a timeout when it
    /// gives up, so a test can end the wait by a signal and not by a clock.
    /// The probe tells how far the job has come.
    pub fn run_blocking_with<F, R>(
        &self,
        work: F,
        wait: impl FnOnce(&Receiver<R>, &JobProbe) -> Result<R, RecvTimeoutError>,
    ) -> Result<R, ImageDecodeError>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let (sender, receiver) = std::sync::mpsc::channel();
        let job = self
            .spawn(move || {
                crate::best_effort::discard(sender.send(work()), "the waiter may have given up");
            })
            .map_err(|PoolRefused| ImageDecodeError::Refused)?;
        let probe = job.probe();
        match wait(&receiver, &probe) {
            Ok(output) => Ok(output),
            Err(RecvTimeoutError::Timeout) => {
                let hung = probe.hung();
                job.cancel();
                // The job may have ended between the end of the wait and
                // the cancel: its output is not a hang.
                match receiver.try_recv() {
                    Ok(output) => Ok(output),
                    Err(_empty) => Err(ImageDecodeError::TimedOut { hung }),
                }
            }
            Err(RecvTimeoutError::Disconnected) => Err(ImageDecodeError::Failed),
        }
    }
}

/// Run a future to completion from synchronous code. Must not be
/// called from inside an async task, where tokio panics.
pub fn block_on<F: Future>(future: F) -> F::Output {
    handle().block_on(future)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_runtimes_workers_and_the_image_pool_count_as_runtime_threads() {
        assert!(is_runtime_thread(Some("torchsnap-core")));
        assert!(is_runtime_thread(Some("torchsnap-default-runtime")));
        assert!(is_runtime_thread(Some(IMAGE_DECODE_THREAD)));
        for other in [Some("main"), Some("settings-dispatch"), Some(""), None] {
            assert!(!is_runtime_thread(other), "{other:?}");
        }
    }

    #[test]
    fn the_default_runtime_names_its_threads_as_the_constant_says() {
        // `block_on` runs on this thread; a spawned task runs on a worker.
        let worker = block_on(async {
            spawn(async { std::thread::current().name().map(str::to_owned) })
                .await
                .expect("the task does not panic")
        });
        assert!(is_runtime_thread(worker.as_deref()), "{worker:?}");
    }

    #[test]
    fn a_spawned_task_is_polled_inside_a_recovery_scope_across_an_await() {
        let in_scope = block_on(async {
            spawn(async {
                let before = crate::panics::is_recovering();
                tokio::task::yield_now().await;
                (before, crate::panics::is_recovering())
            })
            .await
            .expect("the task does not panic")
        });
        assert_eq!(in_scope, (true, true));
        assert!(
            !crate::panics::is_recovering(),
            "the scope ended with the poll"
        );
    }

    #[test]
    fn a_blocking_job_runs_inside_a_recovery_scope() {
        let in_scope = block_on(async {
            spawn_blocking(crate::panics::is_recovering)
                .await
                .expect("the job does not panic")
        });
        assert!(in_scope);
    }

    #[test]
    fn block_on_works_without_an_installed_runtime() {
        assert_eq!(block_on(async { 21 * 2 }), 42);
    }

    #[test]
    fn spawn_runs_the_future_on_the_runtime() {
        let (tx, rx) = std::sync::mpsc::channel();
        spawn(async move {
            tx.send("ran").expect("receiver is waiting");
        });
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(5)),
            Ok("ran")
        );
    }

    #[test]
    fn spawn_blocking_returns_the_result_through_the_join_handle() {
        let result = block_on(async { spawn_blocking(|| 7).await.expect("task not panicked") });
        assert_eq!(result, 7);
    }

    #[test]
    fn handle_is_usable_from_a_plain_thread() {
        let joined = std::thread::spawn(|| block_on(async { "from a thread" }))
            .join()
            .expect("thread not panicked");
        assert_eq!(joined, "from a thread");
    }

    // ---------------------------------------------------------
    // The image pool
    // ---------------------------------------------------------

    use std::sync::mpsc::{Receiver, Sender, channel};

    /// The longest a gate holds a job when nobody opens it. Dropping the
    /// gate's sender opens it at once, so tests end well before this.
    const GATE_LIMIT: Duration = Duration::from_secs(30);

    #[derive(Debug, PartialEq, Eq)]
    enum Moment {
        Entered(u32),
        Left(u32),
    }

    /// A job that logs when it starts and when it ends, and waits for its
    /// gate in between.
    fn logged(log: Sender<Moment>, id: u32, gate: Receiver<()>) -> impl FnOnce() + Send + 'static {
        move || {
            crate::best_effort::discard(log.send(Moment::Entered(id)), "the test may be over");
            crate::best_effort::discard(gate.recv_timeout(GATE_LIMIT), "an opened or dropped gate");
            crate::best_effort::discard(log.send(Moment::Left(id)), "the test may be over");
        }
    }

    /// A job that waits for its gate.
    fn held(gate: Receiver<()>) -> impl FnOnce() + Send + 'static {
        move || {
            crate::best_effort::discard(gate.recv_timeout(GATE_LIMIT), "an opened or dropped gate");
        }
    }

    /// Awaits `job` from the default runtime, a runtime other than the
    /// pool's own, within a bound.
    fn finished<R>(job: PoolJob<R>) -> R {
        block_on(async {
            tokio::time::timeout(GATE_LIMIT, job)
                .await
                .expect("the job ends")
                .expect("the job does not panic")
        })
    }

    /// Awaits a core-pool job from the default runtime within a bound.
    fn core_finished<R>(job: JoinHandle<R>) -> R {
        block_on(async {
            tokio::time::timeout(GATE_LIMIT, job)
                .await
                .expect("the job ends")
                .expect("the job does not panic")
        })
    }

    #[test]
    fn the_shared_pool_runs_jobs_on_threads_named_for_it() {
        let name = finished(
            ImagePool::shared()
                .spawn(|| std::thread::current().name().map(str::to_owned))
                .expect("the pool has room"),
        );
        assert_eq!(name.as_deref(), Some(IMAGE_DECODE_THREAD));
    }

    #[test]
    fn at_most_the_given_number_of_jobs_run_at_once() {
        let pool = ImagePool::new(2);
        let (log, moments) = channel();
        let mut gates = Vec::new();
        let mut jobs = Vec::new();
        for id in 1..=3 {
            let (gate, held_at) = channel();
            gates.push(gate);
            jobs.push(
                pool.spawn(logged(log.clone(), id, held_at))
                    .expect("the pool has room"),
            );
        }
        let next = || moments.recv_timeout(GATE_LIMIT).expect("a moment arrives");
        let mut started = [next(), next()];
        started.sort_by_key(|moment| format!("{moment:?}"));
        assert_eq!(started, [Moment::Entered(1), Moment::Entered(2)]);

        gates[0].send(()).expect("job 1 waits at its gate");
        assert_eq!(next(), Moment::Left(1));
        assert_eq!(next(), Moment::Entered(3));

        drop(gates);
        for job in jobs {
            finished(job);
        }
    }

    #[test]
    fn a_pool_refuses_jobs_beyond_its_limit_and_takes_them_again_when_they_end() {
        let pool = ImagePool::new(2);
        let mut gates = Vec::new();
        let mut jobs = Vec::new();
        for _ in 0..MAX_PENDING {
            let (gate, held_at) = channel();
            gates.push(gate);
            jobs.push(pool.spawn(held(held_at)).expect("the pool has room"));
        }
        assert_eq!(pool.pending(), MAX_PENDING);
        assert!(
            matches!(pool.spawn(|| ()), Err(PoolRefused)),
            "a job beyond the limit was taken"
        );

        drop(gates);
        for job in jobs {
            finished(job);
        }
        assert_eq!(pool.pending(), 0);
        finished(pool.spawn(|| ()).expect("the pool has room again"));
    }

    #[test]
    fn a_panicking_job_fails_alone_and_the_pool_runs_the_next() {
        let pool = ImagePool::new(2);
        let outcome = block_on(async {
            pool.spawn(|| -> u8 { panic!("the decode fails") })
                .expect("the pool has room")
                .await
        });
        assert_eq!(outcome, Err(JobEnd::Panicked));
        assert_eq!(finished(pool.spawn(|| 5).expect("room")), 5);
        assert_eq!(pool.pending(), 0);
    }

    #[test]
    fn hung_jobs_leave_the_core_pool_free() {
        let pool = ImagePool::new(2);
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let jobs = [
            pool.spawn(held(first_at)).expect("room"),
            pool.spawn(held(second_at)).expect("room"),
        ];
        assert_eq!(core_finished(spawn_blocking(|| 9)), 9);
        drop((first, second));
        for job in jobs {
            finished(job);
        }
    }

    #[test]
    fn abandoned_queued_jobs_give_their_slots_back() {
        let pool = ImagePool::new(2);
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let jobs = [
            pool.spawn(held(first_at)).expect("room"),
            pool.spawn(held(second_at)).expect("room"),
        ];

        for round in 0..2 * MAX_PENDING {
            let queued = pool
                .spawn(|| ())
                .unwrap_or_else(|_| panic!("round {round}: the pool refused a job"));
            assert!(!queued.cancel(), "the job had not started");
        }
        assert_eq!(pool.pending(), 2, "only the two held jobs keep a place");

        drop((first, second));
        for job in jobs {
            finished(job);
        }
    }

    #[test]
    fn a_blocking_run_returns_the_output() {
        let pool = ImagePool::new(2);
        assert_eq!(pool.run_blocking(|| 3, GATE_LIMIT), Ok(3));
    }

    #[test]
    fn a_blocking_run_of_a_panicking_job_has_failed() {
        let pool = ImagePool::new(2);
        let outcome = pool.run_blocking(|| -> u8 { panic!("the decode fails") }, GATE_LIMIT);
        assert_eq!(outcome, Err(ImageDecodeError::Failed));
    }

    #[test]
    fn a_blocking_run_that_gives_up_while_queued_times_out_and_its_job_never_runs() {
        let pool = ImagePool::new(2);
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let jobs = [
            pool.spawn(held(first_at)).expect("room"),
            pool.spawn(held(second_at)).expect("room"),
        ];
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = ran.clone();

        // The wait gives up at once: the job is queued behind the two.
        let outcome = pool.run_blocking_with(
            move || flag.store(true, std::sync::atomic::Ordering::SeqCst),
            |_receiver, _probe| Err(RecvTimeoutError::Timeout),
        );
        assert_eq!(outcome, Err(ImageDecodeError::TimedOut { hung: false }));

        drop((first, second));
        for job in jobs {
            finished(job);
        }
        // A job queued behind the cancelled one has run, so the cancelled
        // one had its turn.
        finished(pool.spawn(|| ()).expect("room"));
        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn a_job_that_ran_for_the_grace_when_the_wait_gives_up_is_hung() {
        let pool = ImagePool::new(2).with_start_grace(Duration::ZERO);
        let (gate, at) = channel::<()>();
        let (entered, entered_at) = channel();

        let outcome = pool.run_blocking_with(
            move || {
                crate::best_effort::discard(entered.send(()), "the test may be over");
                crate::best_effort::discard(at.recv_timeout(GATE_LIMIT), "an opened gate");
            },
            |_receiver, _probe| {
                entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
                Err(RecvTimeoutError::Timeout)
            },
        );

        assert_eq!(outcome, Err(ImageDecodeError::TimedOut { hung: true }));
        drop(gate);
    }

    #[test]
    fn a_job_that_started_a_moment_before_the_wait_gave_up_is_not_hung() {
        let pool = ImagePool::new(2).with_start_grace(Duration::from_secs(3600));
        let (gate, at) = channel::<()>();
        let (entered, entered_at) = channel();

        let outcome = pool.run_blocking_with(
            move || {
                crate::best_effort::discard(entered.send(()), "the test may be over");
                crate::best_effort::discard(at.recv_timeout(GATE_LIMIT), "an opened gate");
            },
            |_receiver, _probe| {
                entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
                Err(RecvTimeoutError::Timeout)
            },
        );

        assert_eq!(
            outcome,
            Err(ImageDecodeError::TimedOut { hung: false }),
            "it may be a good picture that is only slow"
        );
        drop(gate);
    }

    #[test]
    fn a_job_that_ended_as_the_wait_gave_up_gives_its_output() {
        let pool = ImagePool::new(2).with_start_grace(Duration::ZERO);

        let outcome = pool.run_blocking_with(
            || 7,
            |_receiver, probe| {
                // The job is over, and its output is in the channel, once
                // the probe says finished.
                for _ in 0..10_000_000 {
                    if probe.finished() {
                        break;
                    }
                    std::thread::yield_now();
                }
                assert!(probe.finished(), "the job never ended");
                Err(RecvTimeoutError::Timeout)
            },
        );

        assert_eq!(outcome, Ok(7));
    }

    #[test]
    fn a_finished_job_is_neither_hung_nor_cancellable() {
        let pool = ImagePool::new(2).with_start_grace(Duration::ZERO);
        let job = pool.spawn(|| ()).expect("room");
        let probe = job.probe();

        for _ in 0..10_000_000 {
            if probe.finished() {
                break;
            }
            std::thread::yield_now();
        }

        assert!(probe.finished());
        assert!(!probe.hung(), "a finished job does not hang");
        assert!(job.cancel(), "a thread took it");
        finished(job);
    }

    // ---------------------------------------------------------
    // The cell's start, arm by arm
    //
    // Through the pool a thread calls `start` once per job, and
    // `PoolJob::cancel` aborts a queued task, which tokio then never runs.
    // The arms for a cancelled, a running and a finished cell are
    // therefore driven on a cell built here, one call after the other.
    // ---------------------------------------------------------

    /// A queued cell holding one place of a counter that starts at 1, and
    /// a handle to the closure's captures: the count of the `Arc` falls
    /// back to 1 once the closure is dropped.
    fn queued_cell(grace: Duration) -> (Cell<impl FnOnce() + Send>, Arc<AtomicUsize>, Arc<()>) {
        let places = Arc::new(AtomicUsize::new(1));
        let captured = Arc::new(());
        let held = Arc::clone(&captured);
        let cell = Cell {
            stage: Mutex::new(Stage::Queued(move || drop(held), Slot(Arc::clone(&places)))),
            grace,
        };
        (cell, places, captured)
    }

    #[test]
    fn a_job_cancelled_before_a_thread_took_it_does_not_start() {
        let (cell, places, captured) = queued_cell(Duration::ZERO);

        assert!(!cell.cancel(), "no thread had taken it");
        assert_eq!(places.load(Ordering::SeqCst), 0, "the place is given back");
        assert_eq!(Arc::strong_count(&captured), 1, "the closure is dropped");

        assert!(cell.start().is_none());
        assert!(
            matches!(*cell.stage(), Stage::Cancelled),
            "starting leaves the job cancelled"
        );
        assert!(!cell.hung());
        assert!(!cell.finished());
    }

    #[test]
    fn a_job_that_already_runs_does_not_start_again() {
        let (cell, _places, _captured) = queued_cell(Duration::ZERO);
        let running = cell.start().expect("a queued job starts");
        let began = match *cell.stage() {
            Stage::Running(began) => began,
            _ => panic!("the first start leaves the job running"),
        };
        // Starting again must keep this instant, so the clock has to have
        // moved on before it does.
        while Instant::now() == began {
            std::hint::spin_loop();
        }

        assert!(cell.start().is_none());
        assert!(
            matches!(*cell.stage(), Stage::Running(again) if again == began),
            "the job runs on from when it began"
        );
        assert!(cell.cancel(), "a thread has taken it");
        drop(running);
    }

    #[test]
    fn a_finished_job_does_not_start_again() {
        let (cell, _places, _captured) = queued_cell(Duration::ZERO);
        let running = cell.start().expect("a queued job starts");
        cell.finish();
        assert!(cell.finished());

        assert!(cell.start().is_none());
        assert!(cell.finished(), "starting leaves the job finished");
        assert!(cell.cancel(), "a thread has taken it");
        assert!(cell.finished(), "cancelling leaves it finished");
        drop(running);
    }

    #[test]
    fn a_blocking_run_beyond_the_limit_is_refused_at_once() {
        let pool = ImagePool::new(2);
        let mut gates = Vec::new();
        let mut jobs = Vec::new();
        for _ in 0..MAX_PENDING {
            let (gate, held_at) = channel();
            gates.push(gate);
            jobs.push(pool.spawn(held(held_at)).expect("room"));
        }
        assert_eq!(
            pool.run_blocking(|| (), GATE_LIMIT),
            Err(ImageDecodeError::Refused)
        );
        drop(gates);
        for job in jobs {
            finished(job);
        }
    }
}
