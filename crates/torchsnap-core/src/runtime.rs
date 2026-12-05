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
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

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

/// Why a blocking run on an [`ImagePool`] gave no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageDecodeError {
    /// The job did not finish in time. `started` tells whether a thread
    /// had taken it: a job that started and does not finish hangs on its
    /// input, while one that never left the queue only waited.
    TimedOut { started: bool },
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
/// its closure and gives its place back at once. A job that never ends
/// keeps its thread and its place until the process restarts.
#[derive(Debug)]
pub struct ImagePool {
    runtime: Runtime,
    pending: Arc<AtomicUsize>,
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
    Started,
    Cancelled,
}

struct Cell<F> {
    stage: Mutex<Stage<F>>,
}

/// What a job's holders can do with it, whatever its closure type.
trait Control: Send + Sync {
    /// Cancels a job no thread has taken; reports whether a thread had
    /// taken it.
    fn cancel(&self) -> bool;
    fn started(&self) -> bool;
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
        match std::mem::replace(&mut *stage, Stage::Started) {
            Stage::Queued(work, slot) => Some((work, slot)),
            Stage::Cancelled => {
                *stage = Stage::Cancelled;
                None
            }
            Stage::Started => None,
        }
    }
}

impl<F: Send> Control for Cell<F> {
    fn cancel(&self) -> bool {
        let dropped = {
            let mut stage = self.stage();
            match std::mem::replace(&mut *stage, Stage::Cancelled) {
                Stage::Queued(work, slot) => Some((work, slot)),
                Stage::Started => {
                    *stage = Stage::Started;
                    return true;
                }
                Stage::Cancelled => None,
            }
        };
        // The captures are dropped outside the lock.
        drop(dropped);
        false
    }

    fn started(&self) -> bool {
        matches!(*self.stage(), Stage::Started)
    }
}

/// Tells whether a [`PoolJob`] has been taken by a thread.
#[derive(Clone)]
pub struct JobProbe(Arc<dyn Control>);

impl JobProbe {
    pub fn started(&self) -> bool {
        self.0.started()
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
        }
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
        });
        let runner = Arc::clone(&cell);
        let handle = self.runtime.handle().spawn_blocking(move || {
            let (work, _slot) = runner.start()?;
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
        let (sender, receiver) = std::sync::mpsc::channel();
        let job = self
            .spawn(move || {
                crate::best_effort::discard(sender.send(work()), "the waiter may have given up");
            })
            .map_err(|PoolRefused| ImageDecodeError::Refused)?;
        match receiver.recv_timeout(timeout) {
            Ok(output) => Ok(output),
            Err(RecvTimeoutError::Timeout) => {
                let started = job.cancel();
                Err(ImageDecodeError::TimedOut { started })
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
    fn a_blocking_run_that_waits_too_long_times_out_and_its_queued_job_never_runs() {
        let pool = ImagePool::new(2);
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let jobs = [
            pool.spawn(held(first_at)).expect("room"),
            pool.spawn(held(second_at)).expect("room"),
        ];
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = ran.clone();
        // The short wait is the behaviour under test, not a pause for sync.
        let outcome = pool.run_blocking(
            move || flag.store(true, std::sync::atomic::Ordering::SeqCst),
            Duration::from_millis(100),
        );
        assert_eq!(outcome, Err(ImageDecodeError::TimedOut { started: false }));

        drop((first, second));
        for job in jobs {
            finished(job);
        }
        // A job queued behind the aborted one has run, so the aborted one
        // had its turn.
        finished(pool.spawn(|| ()).expect("room"));
        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn a_blocking_run_whose_job_started_reports_it_as_started_when_it_times_out() {
        let pool = ImagePool::new(2);
        let (gate, at) = channel::<()>();
        let (entered, entered_at) = channel();
        let outcome = pool.run_blocking(
            move || {
                crate::best_effort::discard(entered.send(()), "the test may be over");
                crate::best_effort::discard(at.recv_timeout(GATE_LIMIT), "an opened gate");
            },
            Duration::from_millis(100),
        );
        assert_eq!(outcome, Err(ImageDecodeError::TimedOut { started: true }));
        assert!(entered_at.try_recv().is_ok(), "the job ran");
        drop(gate);
    }

    #[test]
    fn a_cancelled_queued_job_drops_what_it_captured_at_once() {
        let pool = ImagePool::new(2);
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let jobs = [
            pool.spawn(held(first_at)).expect("room"),
            pool.spawn(held(second_at)).expect("room"),
        ];
        let probe = Arc::new(());
        let capture = Arc::clone(&probe);
        let queued = pool
            .spawn(move || {
                let _capture = capture;
            })
            .expect("room");
        assert_eq!(Arc::strong_count(&probe), 2);

        let started = queued.cancel();

        assert!(!started);
        assert_eq!(Arc::strong_count(&probe), 1, "the bytes are still held");
        drop((first, second));
        for job in jobs {
            finished(job);
        }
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
