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

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
//
// Within the pool each source of pictures (a gadget, a website) gets a
// share: one running job and a short queue. A picture that hangs the
// decoder therefore holds one thread, not all of them, and the jobs
// queued behind it from the same source wait for it instead of taking
// the other threads. A job that runs far longer than any picture needs
// counts as hung: it gives its turn back and the pool starts a thread
// in its place, up to `MAX_HUNG` such threads. A gadget whose job hung
// loses its queue and gets no job for a cooldown; its hung job leaves its
// share, so a job after the cooldown does not wait behind it.
// =========================================================

/// The thread name of the image pool.
pub const IMAGE_DECODE_THREAD: &str = "torchsnap-image-decode";

/// How many jobs of [`ImagePool::shared`] run at once.
pub const IMAGE_DECODE_THREADS: usize = 2;

/// The stack of each decode thread.
const IMAGE_DECODE_STACK_BYTES: usize = 8 * 1024 * 1024;

/// How many jobs a pool holds, running and queued, before it refuses
/// more.
pub const MAX_PENDING: usize = 64;

/// How many jobs of one source wait behind its running job before the
/// pool refuses the source's next one.
pub const MAX_WAITING_PER_SOURCE: usize = 8;

/// How many hung jobs the pool replaces with a thread of their own. Each
/// keeps its thread until it ends, so this bounds the threads a pool can
/// lose to hanging input; past it, a newly hung job keeps its turn.
pub const MAX_HUNG: usize = 6;

/// How long a job runs before the pool counts it as hung. It equals the
/// app's deadline for a picture, after which nobody waits for the job.
pub const HUNG_AFTER: Duration = Duration::from_secs(15);

/// How long a gadget's jobs are refused after its first hung decode.
const FIRST_COOLDOWN: Duration = Duration::from_secs(60);

/// The longest a gadget's jobs are refused after a hung decode.
const MAX_COOLDOWN: Duration = Duration::from_secs(30 * 60);

/// How long a gadget's jobs are refused after its `hangs`th hung decode of
/// the process: [`FIRST_COOLDOWN`], twice that for each further hang, at
/// most [`MAX_COOLDOWN`]. The same picture tends to hang again, so the
/// count never goes back down while the process runs.
fn cooldown_after(hangs: u32) -> Duration {
    let doublings = hangs.saturating_sub(1).min(16);
    FIRST_COOLDOWN
        .saturating_mul(1 << doublings)
        .min(MAX_COOLDOWN)
}

/// The pool refused a job: it already holds [`MAX_PENDING`] of them, the
/// job's source has [`MAX_WAITING_PER_SOURCE`] waiting, or the source is a
/// gadget in the cooldown after a hung decode, or one whose hung job keeps
/// its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolRefused;

/// How long a job must have run when its waiter gives up before the pool
/// counts it as hanging. A job that a thread took a moment before the
/// waiter's deadline is not told from a slow one, and counting it as
/// hanging would fail a good picture for good.
pub const START_GRACE: Duration = Duration::from_secs(2);

/// Who supplied a picture. The pool gives each source its own share.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DecodeSource {
    /// A gadget's icon or picture, by gadget id. A gadget whose decode hung
    /// gets no decodes for a cooldown that grows with each hang.
    Gadget(String),
    /// A website's favicon, by host. A website whose decode hung waits until
    /// that decode ends.
    Website(String),
}

/// Why a blocking run on an [`ImagePool`] gave no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageDecodeError {
    /// The job did not finish in time. `hung` tells whether it had been
    /// running for at least the pool's grace: such a job hangs on its
    /// input, while one that waited in the queue, or only just started,
    /// may be fine.
    TimedOut { hung: bool },
    /// The pool refused the job.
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

/// The time source of a pool; a test passes one it advances by hand.
pub type PoolClock = Arc<dyn Fn() -> Instant + Send + Sync>;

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
/// refuses more at once. A job reaches a thread only when its source has
/// no other job running and one of the pool's turns is free; until then
/// it waits in the pool's own queues, where cancelling it drops its
/// closure and gives its place back at once. A job that never ends keeps
/// its thread until the process restarts; its gadget gets no job for a
/// cooldown that grows with each hang.
pub struct ImagePool {
    /// Owns the threads; jobs reach them through the scheduler's handle.
    _runtime: Runtime,
    pending: Arc<AtomicUsize>,
    grace: Duration,
    scheduler: Arc<Scheduler>,
}

impl std::fmt::Debug for ImagePool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ImagePool")
            .field("pending", &self.pending())
            .finish_non_exhaustive()
    }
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
    clock: PoolClock,
}

/// What a job's holders can do with it, whatever its closure type.
trait Control: Send + Sync {
    /// Cancels a job no thread has taken; reports whether a thread had
    /// taken it.
    fn cancel(&self) -> bool;
    /// Whether the job has been running for at least the grace.
    fn hung(&self) -> bool;
    fn finished(&self) -> bool;
    fn cancelled(&self) -> bool;
    /// When a thread took the job, while it runs.
    fn running_since(&self) -> Option<Instant>;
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
        match std::mem::replace(&mut *stage, Stage::Running((self.clock)())) {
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
        let now = (self.clock)();
        matches!(*self.stage(), Stage::Running(since) if now.saturating_duration_since(since) >= self.grace)
    }

    fn finished(&self) -> bool {
        matches!(*self.stage(), Stage::Finished)
    }

    fn cancelled(&self) -> bool {
        matches!(*self.stage(), Stage::Cancelled)
    }

    fn running_since(&self) -> Option<Instant> {
        match *self.stage() {
            Stage::Running(since) => Some(since),
            _ => None,
        }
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
    output: tokio::sync::oneshot::Receiver<Result<R, JobEnd>>,
    control: Arc<dyn Control>,
}

impl<R> PoolJob<R> {
    /// Cancels the job. One that no thread has taken never runs and drops
    /// its closure at once. Returns whether a thread had taken it, in which
    /// case it runs on.
    pub fn cancel(&self) -> bool {
        self.control.cancel()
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
        // A cancelled job may wait in the pool's queues until its turn
        // comes, still holding its sender; it has no output to wait for.
        if self.control.cancelled() {
            return std::task::Poll::Ready(Err(JobEnd::Cancelled));
        }
        std::pin::Pin::new(&mut self.output)
            .poll(cx)
            .map(|received| received.unwrap_or(Err(JobEnd::Cancelled)))
    }
}

// ---------------------------------------------------------
// Shares
// ---------------------------------------------------------

/// Whose share a job takes: a named source, or a share of its own for a
/// job submitted without one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ShareKey {
    Source(DecodeSource),
    Own(u64),
}

/// Hands one waiting job to a thread of the pool's runtime.
type Launch = Box<dyn FnOnce(&Handle) + Send>;

struct Waiting {
    id: u64,
    control: Arc<dyn Control>,
    launch: Launch,
}

struct RunningJob {
    id: u64,
    control: Arc<dyn Control>,
    /// The job counts as hung.
    hung: bool,
    /// The job counts as hung and its turn went to another job.
    turn_returned: bool,
}

#[derive(Default)]
struct Share {
    running: Option<RunningJob>,
    waiting: VecDeque<Waiting>,
}

impl Share {
    fn idle(&self) -> bool {
        self.running.is_none() && self.waiting.is_empty()
    }
}

/// A gadget's hung decodes of the process and when its jobs are taken
/// again.
struct Cooldown {
    hangs: u32,
    until: Instant,
}

struct Shares {
    /// Turns no job holds. A turn is the right to run one job that does
    /// not count as hung.
    free_turns: usize,
    /// Hung jobs that gave their turn back and still hold a thread.
    replaced: usize,
    next_id: u64,
    /// Sources with a waiting job and none running, in the order they
    /// became ready.
    ready: VecDeque<ShareKey>,
    shares: HashMap<ShareKey, Share>,
    /// By gadget id, for every gadget whose decode hung.
    cooldowns: HashMap<String, Cooldown>,
    /// Hung gadget jobs that left their share and hold a thread of their
    /// own, by id.
    detached: HashSet<u64>,
}

/// The pool's queues and turns, shared with the runners so a finishing
/// job can hand its turn on.
struct Scheduler {
    shares: Mutex<Shares>,
    handle: Handle,
    hung_after: Duration,
    clock: PoolClock,
    /// Whether the log already says that no more hung jobs are replaced.
    replacement_limit_logged: AtomicBool,
}

/// What a change of the shares leaves to do outside the lock: jobs to
/// hand to threads, and closures of cancelled jobs to drop.
#[derive(Default)]
struct AfterLock {
    launches: Vec<Launch>,
    dropped: Vec<Waiting>,
}

impl AfterLock {
    fn run(self, handle: &Handle) {
        // Cancelling drops a job's closure, whose captures may do anything
        // on drop, submitting to this pool included, so it happens here and
        // never under the lock.
        for waiting in self.dropped {
            waiting.control.cancel();
        }
        for launch in self.launches {
            launch(handle);
        }
    }
}

impl Scheduler {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shares> {
        // The lock is held for queue updates only, never across a job.
        self.shares.lock().expect("shares lock is not poisoned")
    }

    /// Queues a job for `key`, or refuses it.
    fn submit(&self, key: ShareKey, waiting: Waiting) -> Result<(), PoolRefused> {
        let mut after = AfterLock::default();
        let mut guard = self.lock();
        self.mark_overdue(&mut guard, &mut after);
        let shares = &mut *guard;
        let share = shares.shares.entry(key.clone()).or_default();
        // Cancelled jobs still sit in the queue until their turn; they do
        // not count against the source's share.
        let (kept, cancelled): (VecDeque<_>, VecDeque<_>) = share
            .waiting
            .drain(..)
            .partition(|queued| !queued.control.cancelled());
        share.waiting = kept;
        after.dropped.extend(cancelled);
        let now = (self.clock)();
        let cooling = match &key {
            ShareKey::Source(DecodeSource::Gadget(id)) => {
                shares.cooldowns.get(id).is_some_and(|cooldown| now < cooldown.until)
                    // A hung job past the bound keeps its share; nothing
                    // waits behind it.
                    || share.running.as_ref().is_some_and(|running| running.hung)
            }
            _ => false,
        };
        let outcome = if cooling || share.waiting.len() >= MAX_WAITING_PER_SOURCE {
            after.dropped.push(waiting);
            Err(PoolRefused)
        } else {
            let becomes_ready = share.running.is_none() && share.waiting.is_empty();
            share.waiting.push_back(waiting);
            if becomes_ready {
                shares.ready.push_back(key);
            }
            Ok(())
        };
        self.dispatch(shares, &mut after);
        drop(guard);
        after.run(&self.handle);
        outcome
    }

    /// The job `id` of `key` ended: its turn, unless it gave that back as
    /// hung, goes to the next job.
    fn ended(&self, key: &ShareKey, id: u64) {
        let mut after = AfterLock::default();
        let mut shares = self.lock();
        let Shares {
            free_turns,
            replaced,
            ready,
            shares: by_key,
            detached,
            ..
        } = &mut *shares;
        if let Some(share) = by_key.get_mut(key)
            && share
                .running
                .as_ref()
                .is_some_and(|running| running.id == id)
        {
            let running = share.running.take().expect("checked above");
            if running.turn_returned {
                *replaced -= 1;
            } else {
                *free_turns += 1;
            }
            if !share.waiting.is_empty() {
                ready.push_back(key.clone());
            }
            if share.idle() {
                by_key.remove(key);
            }
        } else if detached.remove(&id) {
            *replaced -= 1;
        }
        self.mark_overdue(&mut shares, &mut after);
        self.dispatch(&mut shares, &mut after);
        drop(shares);
        after.run(&self.handle);
    }

    /// Judges every running job by how long it has run, and hands the
    /// turns of the hung ones on.
    fn check_overdue(&self) {
        let mut after = AfterLock::default();
        let mut shares = self.lock();
        self.mark_overdue(&mut shares, &mut after);
        self.dispatch(&mut shares, &mut after);
        drop(shares);
        after.run(&self.handle);
    }

    /// Counts every running job that has run for `hung_after` as hung.
    fn mark_overdue(&self, shares: &mut Shares, after: &mut AfterLock) {
        let now = (self.clock)();
        let overdue: Vec<(ShareKey, u64)> = shares
            .shares
            .iter()
            .filter_map(|(key, share)| {
                let running = share.running.as_ref()?;
                let since = running.control.running_since()?;
                (!running.hung && now.saturating_duration_since(since) >= self.hung_after)
                    .then(|| (key.clone(), running.id))
            })
            .collect();
        for (key, id) in overdue {
            self.mark(shares, &key, id, after);
        }
    }

    /// Counts job `id` of `key` as hung, once: its turn goes to the next
    /// job while fewer than [`MAX_HUNG`] hung jobs hold a thread. A
    /// gadget's queue is dropped, its jobs are refused for its cooldown,
    /// and a hung job that gave its turn back leaves the share, so the
    /// gadget's job after the cooldown runs beside it. Nothing happens when
    /// that job no longer runs, so a mark cannot fall on the job that took
    /// its place.
    fn mark(&self, shares: &mut Shares, key: &ShareKey, id: u64, after: &mut AfterLock) {
        let Shares {
            free_turns,
            replaced,
            shares: by_key,
            cooldowns,
            detached,
            ..
        } = shares;
        let Some(share) = by_key.get_mut(key) else {
            return;
        };
        let Some(running) = share.running.as_mut().filter(|running| running.id == id) else {
            return;
        };
        if running.hung {
            return;
        }
        running.hung = true;
        if *replaced < MAX_HUNG {
            running.turn_returned = true;
            *replaced += 1;
            *free_turns += 1;
        } else if !self.replacement_limit_logged.swap(true, Ordering::SeqCst) {
            log::warn!(
                "{MAX_HUNG} picture decodes hang; the next hung decode keeps its thread's turn"
            );
        }
        let detach = running.turn_returned;
        let ShareKey::Source(DecodeSource::Gadget(gadget)) = key else {
            return;
        };
        let now = (self.clock)();
        let cooldown = cooldowns.entry(gadget.clone()).or_insert(Cooldown {
            hangs: 0,
            until: now,
        });
        cooldown.hangs = cooldown.hangs.saturating_add(1);
        cooldown.until = now + cooldown_after(cooldown.hangs);
        after.dropped.extend(share.waiting.drain(..));
        if detach {
            detached.insert(id);
            by_key.remove(key);
        }
    }

    /// Hands waiting jobs to threads while turns are free, one source
    /// after the other.
    fn dispatch(&self, shares: &mut Shares, after: &mut AfterLock) {
        while shares.free_turns > 0 {
            let Some(key) = shares.ready.pop_front() else {
                return;
            };
            let Some(share) = shares.shares.get_mut(&key) else {
                continue;
            };
            if share.running.is_some() {
                continue;
            }
            // A cancelled job gives its place in the queue to the next.
            let next = loop {
                match share.waiting.pop_front() {
                    Some(queued) if queued.control.cancelled() => after.dropped.push(queued),
                    other => break other,
                }
            };
            let Some(next) = next else {
                if share.idle() {
                    shares.shares.remove(&key);
                }
                continue;
            };
            share.running = Some(RunningJob {
                id: next.id,
                control: Arc::clone(&next.control),
                hung: false,
                turn_returned: false,
            });
            shares.free_turns -= 1;
            after.launches.push(next.launch);
        }
    }
}

/// Tells the scheduler that a job ended when its runner leaves, also by a
/// panic.
struct EndOnDrop {
    scheduler: Arc<Scheduler>,
    key: ShareKey,
    id: u64,
}

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.scheduler.ended(&self.key, self.id);
    }
}

impl ImagePool {
    /// A pool that runs `threads` jobs at once, plus up to [`MAX_HUNG`]
    /// threads for jobs that hang.
    pub fn new(threads: usize) -> Self {
        // A stack overflow aborts the process and no panic scope catches
        // it, so the decode threads get more than tokio's default 2 MiB
        // for deeply nested input.
        let runtime = Builder::new_current_thread()
            .max_blocking_threads(threads + MAX_HUNG)
            .thread_stack_size(IMAGE_DECODE_STACK_BYTES)
            .thread_name(IMAGE_DECODE_THREAD)
            .build()
            .expect("a current-thread runtime can be built");
        let clock: PoolClock = Arc::new(Instant::now);
        let scheduler = Arc::new(Scheduler {
            shares: Mutex::new(Shares {
                free_turns: threads,
                replaced: 0,
                next_id: 0,
                ready: VecDeque::new(),
                shares: HashMap::new(),
                cooldowns: HashMap::new(),
                detached: HashSet::new(),
            }),
            handle: runtime.handle().clone(),
            hung_after: HUNG_AFTER,
            clock,
            replacement_limit_logged: AtomicBool::new(false),
        });
        Self {
            _runtime: runtime,
            pending: Arc::new(AtomicUsize::new(0)),
            grace: START_GRACE,
            scheduler,
        }
    }

    /// The pool with `grace` in place of [`START_GRACE`].
    #[must_use]
    pub fn with_start_grace(mut self, grace: Duration) -> Self {
        self.grace = grace;
        self
    }

    /// The pool reading the time from `clock`, for tests that move time
    /// on by hand. Set before the first job.
    #[must_use]
    pub fn with_clock(mut self, clock: PoolClock) -> Self {
        Arc::get_mut(&mut self.scheduler)
            .expect("the clock is set before the first job, when nothing shares the scheduler")
            .clock = clock;
        self
    }

    /// The pool with `hung_after` in place of [`HUNG_AFTER`]. Set before
    /// the first job.
    #[must_use]
    pub fn with_hung_after(mut self, hung_after: Duration) -> Self {
        Arc::get_mut(&mut self.scheduler)
            .expect("the limit is set before the first job, when nothing shares the scheduler")
            .hung_after = hung_after;
        self
    }

    /// The pool of the whole process, [`IMAGE_DECODE_THREADS`] jobs at once.
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<ImagePool> = OnceLock::new();
        SHARED.get_or_init(|| Self::new(IMAGE_DECODE_THREADS))
    }

    /// How many jobs the pool holds, running and queued.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    /// Queues `work` in a share of its own. For work whose input has no
    /// source to share with; a picture from a gadget or a website goes
    /// through [`spawn_for`](Self::spawn_for).
    pub fn spawn<F, R>(&self, work: F) -> Result<PoolJob<R>, PoolRefused>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let own = {
            let mut shares = self.scheduler.lock();
            shares.next_id += 1;
            shares.next_id
        };
        self.submit(ShareKey::Own(own), work)
    }

    /// Queues `work` in the share of `source`. A panic of the job is caught
    /// and counts as recovered for the panic hook.
    pub fn spawn_for<F, R>(&self, source: DecodeSource, work: F) -> Result<PoolJob<R>, PoolRefused>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.submit(ShareKey::Source(source), work)
    }

    /// Turns no job holds, for tests of the shares.
    #[cfg(test)]
    fn free_turns(&self) -> usize {
        self.scheduler.lock().free_turns
    }

    /// Hung jobs that gave their turn back, for tests of the shares.
    #[cfg(test)]
    fn replaced(&self) -> usize {
        self.scheduler.lock().replaced
    }

    /// Whether a job of `source` holds a thread, for tests of the shares.
    #[cfg(test)]
    fn runs(&self, source: &DecodeSource) -> bool {
        self.scheduler
            .lock()
            .shares
            .get(&ShareKey::Source(source.clone()))
            .is_some_and(|share| share.running.is_some())
    }

    /// Judges every running job by how long it has run: one that has run
    /// for [`HUNG_AFTER`] counts as hung and its turn goes on. The pool
    /// checks this on every submit and every end of a job; a waiter whose
    /// deadline passed calls it too, so jobs queued behind hung ones need
    /// not wait for the next submit. The waiter names no job: a deadline
    /// counts queue time, and a job's own running time alone tells a hung
    /// decode from a slow one that waited.
    pub fn check_overdue(&self) {
        self.scheduler.check_overdue();
    }

    /// Marks job `id` of `source` as hung, for tests of a mark that comes
    /// after the job ended.
    #[cfg(test)]
    fn mark_job(&self, source: &DecodeSource, id: u64) {
        let mut after = AfterLock::default();
        let mut shares = self.scheduler.lock();
        self.scheduler.mark(
            &mut shares,
            &ShareKey::Source(source.clone()),
            id,
            &mut after,
        );
        self.scheduler.dispatch(&mut shares, &mut after);
        drop(shares);
        after.run(&self.scheduler.handle);
    }

    /// The id of the job of `source` that holds a thread, for tests.
    #[cfg(test)]
    fn running_id(&self, source: &DecodeSource) -> Option<u64> {
        self.scheduler
            .lock()
            .shares
            .get(&ShareKey::Source(source.clone()))
            .and_then(|share| share.running.as_ref())
            .map(|running| running.id)
    }

    fn submit<F, R>(&self, key: ShareKey, work: F) -> Result<PoolJob<R>, PoolRefused>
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
            clock: Arc::clone(&self.scheduler.clock),
        });
        let (sender, output) = tokio::sync::oneshot::channel();
        let id = {
            let mut shares = self.scheduler.lock();
            shares.next_id += 1;
            shares.next_id
        };
        let runner = Arc::clone(&cell);
        let end = EndOnDrop {
            scheduler: Arc::clone(&self.scheduler),
            key: key.clone(),
            id,
        };
        let launch: Launch = Box::new(move |handle: &Handle| {
            // The join handle is not kept: the output travels through the
            // channel, and the end through `EndOnDrop`.
            drop(handle.spawn_blocking(move || {
                // Dropped on every way out: a cancelled job ends at once.
                let end = end;
                let Some((work, slot)) = runner.start() else {
                    return;
                };
                let outcome = {
                    let _finish = FinishOnDrop(&runner);
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        crate::panics::recovering(work)
                    }))
                    .map_err(|_panic| JobEnd::Panicked)
                };
                // The place and the turn are given back before the output
                // is sent, so a waiter that has the output sees the pool
                // without this job.
                drop(slot);
                drop(end);
                crate::best_effort::discard(sender.send(outcome), "the waiter may have given up");
            }));
        });
        let control: Arc<dyn Control> = cell;
        // A refused job's cell holds its slot until it is dropped here.
        self.scheduler.submit(
            key,
            Waiting {
                id,
                control: Arc::clone(&control),
                launch,
            },
        )?;
        Ok(PoolJob { output, control })
    }

    /// Runs `work` in the share of `source` and waits for its output from
    /// synchronous code, for at most `timeout`. The wait includes the time
    /// in the queue. After a timeout the job is cancelled: one that no
    /// thread has taken never runs, one that runs keeps its thread.
    pub fn run_blocking<F, R>(
        &self,
        source: DecodeSource,
        work: F,
        timeout: Duration,
    ) -> Result<R, ImageDecodeError>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.run_blocking_with(source, work, |receiver, _probe| {
            receiver.recv_timeout(timeout)
        })
    }

    /// [`run_blocking`](Self::run_blocking) with the wait in the caller's
    /// hands: `wait` blocks on the receiver and answers a timeout when it
    /// gives up, so a test can end the wait by a signal and not by a clock.
    /// The probe tells how far the job has come.
    pub fn run_blocking_with<F, R>(
        &self,
        source: DecodeSource,
        work: F,
        wait: impl FnOnce(&Receiver<R>, &JobProbe) -> Result<R, RecvTimeoutError>,
    ) -> Result<R, ImageDecodeError>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let (sender, receiver) = std::sync::mpsc::channel();
        let job = self
            .spawn_for(source, move || {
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
                    Err(_empty) => {
                        self.check_overdue();
                        Err(ImageDecodeError::TimedOut { hung })
                    }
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
        assert_eq!(
            pool.run_blocking(website("t.example"), || 3, GATE_LIMIT),
            Ok(3)
        );
    }

    #[test]
    fn a_blocking_run_of_a_panicking_job_has_failed() {
        let pool = ImagePool::new(2);
        let outcome = pool.run_blocking(
            website("t.example"),
            || -> u8 { panic!("the decode fails") },
            GATE_LIMIT,
        );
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
            website("t.example"),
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
            website("t.example"),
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
            website("t.example"),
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
            website("t.example"),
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
    // Through the pool a thread calls `start` once per job, and only for a
    // job the pool hands to a thread. The arms for a cancelled, a running
    // and a finished cell are therefore driven on a cell built here, one
    // call after the other.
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
            clock: Arc::new(Instant::now),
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
            pool.run_blocking(website("t.example"), || (), GATE_LIMIT),
            Err(ImageDecodeError::Refused)
        );
        drop(gates);
        for job in jobs {
            finished(job);
        }
    }
    // ---------------------------------------------------------
    // Shares per source
    // ---------------------------------------------------------

    /// How long a test waits for a job it expects to end. A job held
    /// behind a hung one would wait for `GATE_LIMIT` instead.
    const SHORT: Duration = Duration::from_secs(5);

    fn gadget(id: &str) -> DecodeSource {
        DecodeSource::Gadget(id.to_owned())
    }

    fn website(host: &str) -> DecodeSource {
        DecodeSource::Website(host.to_owned())
    }

    /// Awaits `job` for at most [`SHORT`]; `None` when it did not end.
    fn ended_soon<R>(job: PoolJob<R>) -> Option<Result<R, JobEnd>> {
        block_on(async { tokio::time::timeout(SHORT, job).await.ok() })
    }

    /// A clock the test moves on by hand.
    fn manual_clock() -> (PoolClock, Arc<Mutex<Instant>>) {
        let now = Arc::new(Mutex::new(Instant::now()));
        let read = Arc::clone(&now);
        let clock: PoolClock = Arc::new(move || *read.lock().expect("clock lock"));
        (clock, now)
    }

    fn advance(now: &Mutex<Instant>, by: Duration) {
        let mut now = now.lock().expect("clock lock");
        *now += by;
    }

    /// A job that says when it starts and then waits for its gate.
    fn entering(entered: Sender<()>, gate: Receiver<()>) -> impl FnOnce() + Send + 'static {
        move || {
            crate::best_effort::discard(entered.send(()), "the test may be over");
            crate::best_effort::discard(gate.recv_timeout(GATE_LIMIT), "an opened or dropped gate");
        }
    }

    #[test]
    fn a_source_holding_its_jobs_does_not_delay_another_source() {
        let pool = ImagePool::new(2);
        let (first, first_at) = channel();
        let (second, second_at) = channel();
        let held_jobs = [
            pool.spawn_for(gadget("a"), held(first_at)).expect("room"),
            pool.spawn_for(gadget("a"), held(second_at)).expect("room"),
        ];

        let other = pool.spawn_for(gadget("b"), || 5).expect("room");
        assert_eq!(ended_soon(other), Some(Ok(5)), "b waited behind a");

        drop((first, second));
        for job in held_jobs {
            finished(job);
        }
    }

    #[test]
    fn a_sources_second_job_waits_until_its_first_ends() {
        let pool = ImagePool::new(2);
        let (log, moments) = channel();
        let (first_gate, first_at) = channel();
        let (second_gate, second_at) = channel();
        let first = pool
            .spawn_for(gadget("a"), logged(log.clone(), 1, first_at))
            .expect("room");
        let second = pool
            .spawn_for(gadget("a"), logged(log.clone(), 2, second_at))
            .expect("room");
        let next = || moments.recv_timeout(GATE_LIMIT).expect("a moment arrives");
        assert_eq!(next(), Moment::Entered(1));

        // A free thread runs another source's job while the second one
        // still waits for the first.
        assert_eq!(
            ended_soon(pool.spawn_for(gadget("b"), || ()).expect("room")),
            Some(Ok(()))
        );
        assert!(
            moments.try_recv().is_err(),
            "the second job started beside the first"
        );

        first_gate.send(()).expect("job 1 waits at its gate");
        assert_eq!(next(), Moment::Left(1));
        assert_eq!(next(), Moment::Entered(2));
        drop(second_gate);
        finished(first);
        finished(second);
    }

    #[test]
    fn a_ninth_waiting_job_of_one_source_is_refused() {
        let pool = ImagePool::new(2);
        let (gate, at) = channel();
        let mut jobs = vec![pool.spawn_for(gadget("a"), held(at)).expect("room")];
        for _ in 0..MAX_WAITING_PER_SOURCE {
            jobs.push(pool.spawn_for(gadget("a"), || ()).expect("room"));
        }
        assert!(matches!(
            pool.spawn_for(gadget("a"), || ()),
            Err(PoolRefused)
        ));
        assert!(
            pool.spawn_for(gadget("b"), || ()).is_ok(),
            "another source still has room"
        );

        drop(gate);
        for job in jobs {
            finished(job);
        }
    }

    #[test]
    fn two_hung_sources_do_not_stop_a_third() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(2).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate_a, at_a) = channel();
        let (gate_b, at_b) = channel();
        let held_jobs = [
            pool.spawn_for(website("a.example"), entering(entered.clone(), at_a))
                .expect("room"),
            pool.spawn_for(website("b.example"), entering(entered, at_b))
                .expect("room"),
        ];
        for _ in 0..2 {
            entered_at
                .recv_timeout(GATE_LIMIT)
                .expect("both jobs start");
        }

        advance(&now, HUNG_AFTER + Duration::from_secs(1));
        let third = pool.spawn_for(website("c.example"), || 7).expect("room");
        assert_eq!(
            ended_soon(third),
            Some(Ok(7)),
            "the hung jobs held every thread"
        );

        drop((gate_a, gate_b));
        for job in held_jobs {
            finished(job);
        }
    }

    #[test]
    fn past_max_hung_a_newly_hung_job_keeps_its_turn() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (entered, entered_at) = channel();
        let mut gates = Vec::new();
        let mut jobs = Vec::new();
        for index in 0..=MAX_HUNG {
            let (gate, at) = channel();
            gates.push(gate);
            jobs.push(
                pool.spawn_for(
                    website(&format!("{index}.example")),
                    entering(entered.clone(), at),
                )
                .expect("room"),
            );
            entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
            advance(&now, HUNG_AFTER + Duration::from_secs(1));
        }
        // The last submit found the job before it hung; one more submit
        // finds the last one hung, with `MAX_HUNG` threads replaced.
        let late = website("late.example");
        let waiting = pool.spawn_for(late.clone(), || ()).expect("room");
        assert_eq!(
            pool.replaced(),
            MAX_HUNG,
            "the hung job past the limit was replaced too"
        );
        assert!(!pool.runs(&late), "the late job took the hung job's turn");
        assert_eq!(pool.free_turns(), 0);

        drop(gates);
        for job in jobs {
            finished(job);
        }
        finished(waiting);
    }

    #[test]
    fn a_hung_job_that_ends_gives_no_second_turn_back() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(2).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let hung = pool
            .spawn_for(website("a.example"), entering(entered, at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
        advance(&now, HUNG_AFTER + Duration::from_secs(1));
        finished(pool.spawn_for(website("b.example"), || ()).expect("room"));
        assert_eq!(pool.free_turns(), 2, "the hung job gave its turn back");

        drop(gate);
        finished(hung);
        assert_eq!(
            pool.free_turns(),
            2,
            "its end gave a turn back a second time"
        );
    }

    /// Make a job of `source` hang: it starts, the clock passes the mark
    /// of a hung job and the pool judges it. The sender opens its gate.
    fn hang(
        pool: &ImagePool,
        now: &Mutex<Instant>,
        source: DecodeSource,
    ) -> (PoolJob<()>, Sender<()>) {
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let job = pool.spawn_for(source, entering(entered, at)).expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
        advance(now, HUNG_AFTER + Duration::from_secs(1));
        pool.check_overdue();
        (job, gate)
    }

    #[test]
    fn a_gadget_whose_decode_hung_gets_another_chance_after_a_minute() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (hung, gate) = hang(&pool, &now, gadget("g"));

        advance(&now, Duration::from_secs(59));
        assert!(matches!(
            pool.spawn_for(gadget("g"), || 7),
            Err(PoolRefused)
        ));
        advance(&now, Duration::from_secs(1));
        let retry = pool
            .spawn_for(gadget("g"), || 7)
            .expect("taken after the cooldown");
        assert_eq!(finished(retry), 7, "it runs beside the hung job");

        drop(gate);
        finished(hung);
    }

    #[test]
    fn each_further_hang_of_a_gadget_doubles_its_wait() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (first, first_gate) = hang(&pool, &now, gadget("g"));
        advance(&now, Duration::from_secs(60));
        let (second, second_gate) = hang(&pool, &now, gadget("g"));

        advance(&now, Duration::from_secs(119));
        assert!(matches!(
            pool.spawn_for(gadget("g"), || ()),
            Err(PoolRefused)
        ));
        advance(&now, Duration::from_secs(1));
        finished(
            pool.spawn_for(gadget("g"), || ())
                .expect("taken after two minutes"),
        );

        drop((first_gate, second_gate));
        finished(first);
        finished(second);
    }

    #[test]
    fn the_wait_after_a_hang_doubles_up_to_half_an_hour() {
        let minutes = |n: u64| Duration::from_secs(60 * n);
        assert_eq!(cooldown_after(1), minutes(1));
        assert_eq!(cooldown_after(2), minutes(2));
        assert_eq!(cooldown_after(5), minutes(16));
        assert_eq!(cooldown_after(6), minutes(30), "32 minutes are capped");
        assert_eq!(cooldown_after(7), minutes(30));
        assert_eq!(cooldown_after(u32::MAX), minutes(30));
    }

    #[test]
    fn a_retry_that_hangs_at_the_bound_keeps_its_turn_and_the_gadget_is_refused_not_queued() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let mut hung = vec![hang(&pool, &now, gadget("g"))];
        for other in 1..MAX_HUNG {
            hung.push(hang(&pool, &now, gadget(&format!("h{other}"))));
        }
        assert_eq!(pool.replaced(), MAX_HUNG);

        // The cooldown of g ran out while the others hung; its retry hangs
        // too, past the bound, so it keeps the pool's only turn.
        let (retry, retry_gate) = hang(&pool, &now, gadget("g"));
        assert_eq!(pool.replaced(), MAX_HUNG);
        assert_eq!(pool.free_turns(), 0);
        advance(&now, Duration::from_secs(120));
        assert!(
            matches!(pool.spawn_for(gadget("g"), || ()), Err(PoolRefused)),
            "nothing of g waits behind its hung job"
        );

        drop(retry_gate);
        finished(retry);
        finished(
            pool.spawn_for(gadget("g"), || ())
                .expect("taken once the hung job ended"),
        );
        for (job, gate) in hung {
            drop(gate);
            finished(job);
        }
    }

    #[test]
    fn a_gadget_whose_decode_hung_loses_its_queue_and_is_refused_during_its_cooldown() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let hung = pool
            .spawn_for(gadget("g"), entering(entered, at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
        let queued = pool.spawn_for(gadget("g"), || 1).expect("room");

        advance(&now, HUNG_AFTER + Duration::from_secs(1));
        finished(pool.spawn_for(gadget("other"), || ()).expect("room"));

        assert_eq!(ended_soon(queued), Some(Err(JobEnd::Cancelled)));
        assert!(matches!(
            pool.spawn_for(gadget("g"), || ()),
            Err(PoolRefused)
        ));

        drop(gate);
        finished(hung);
        assert!(
            matches!(pool.spawn_for(gadget("g"), || ()), Err(PoolRefused)),
            "the gadget stays refused after its hung job ended, until its cooldown ends"
        );
    }

    #[test]
    fn a_website_whose_decode_hung_keeps_its_queue_until_that_decode_ends() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let hung = pool
            .spawn_for(website("w.example"), entering(entered.clone(), at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
        let (queued_gate, queued_at) = channel();
        let queued = pool
            .spawn_for(website("w.example"), entering(entered, queued_at))
            .expect("room");

        advance(&now, HUNG_AFTER + Duration::from_secs(1));
        finished(
            pool.spawn_for(website("other.example"), || ())
                .expect("room"),
        );

        // The other website's job ran on the hung job's turn and gave it
        // back; the queued job of the hung website did not take it.
        assert_eq!(
            pool.free_turns(),
            1,
            "the queued job runs beside the hung one"
        );
        assert!(!pool.runs(&website("other.example")));
        assert!(
            entered_at.try_recv().is_err(),
            "the queued job started beside the hung one"
        );

        drop(gate);
        finished(hung);
        entered_at
            .recv_timeout(GATE_LIMIT)
            .expect("the queued job starts once the hung one ended");
        drop(queued_gate);
        finished(queued);
    }

    // ---------------------------------------------------------
    // Judging jobs by their own running time
    // ---------------------------------------------------------

    #[test]
    fn a_check_hands_the_turn_of_a_hung_job_to_a_queued_one() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let hung = pool
            .spawn_for(website("a.example"), entering(entered.clone(), at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
        let (queued_gate, queued_at) = channel();
        let queued = pool
            .spawn_for(website("b.example"), entering(entered, queued_at))
            .expect("room");

        advance(&now, HUNG_AFTER + Duration::from_secs(1));
        pool.check_overdue();

        entered_at
            .recv_timeout(SHORT)
            .expect("the queued job got the hung job's turn");
        assert_eq!(pool.replaced(), 1);
        drop((gate, queued_gate));
        finished(hung);
        finished(queued);
    }

    #[test]
    fn a_check_leaves_a_job_that_has_run_for_less_than_hung_after() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let slow = pool
            .spawn_for(gadget("g"), entering(entered, at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");

        advance(&now, HUNG_AFTER - Duration::from_secs(1));
        pool.check_overdue();

        assert_eq!(pool.replaced(), 0);
        assert_eq!(pool.free_turns(), 0);
        assert!(
            pool.spawn_for(gadget("g"), || ()).is_ok(),
            "a slow gadget was refused"
        );
        drop(gate);
        finished(slow);
    }

    /// The job a mark was meant for ended and the next job of its source
    /// took the turn before the mark came. The mark names the ended job,
    /// so it leaves the next one alone.
    #[test]
    fn a_mark_that_comes_after_its_job_ended_leaves_the_next_job_alone() {
        let pool = ImagePool::new(1);
        let source = website("w.example");
        let (entered, entered_at) = channel();
        let (first_gate, first_at) = channel();
        let first = pool
            .spawn_for(source.clone(), entering(entered.clone(), first_at))
            .expect("room");
        entered_at
            .recv_timeout(GATE_LIMIT)
            .expect("the first job starts");
        let first_id = pool.running_id(&source).expect("the first job runs");
        let (second_gate, second_at) = channel();
        let second = pool
            .spawn_for(source.clone(), entering(entered, second_at))
            .expect("room");

        first_gate
            .send(())
            .expect("the first job waits at its gate");
        finished(first);
        entered_at
            .recv_timeout(GATE_LIMIT)
            .expect("the second job starts");
        assert_ne!(pool.running_id(&source), Some(first_id));

        pool.mark_job(&source, first_id);

        assert_eq!(pool.replaced(), 0, "the mark fell on the next job");
        assert_eq!(pool.free_turns(), 0, "the next job gave its turn away");
        drop(second_gate);
        finished(second);
    }

    /// A deadline counts queue time: a job that waited 13 seconds and ran
    /// for 2 has not hung, though the probe's grace has passed.
    #[test]
    fn a_gadget_whose_wait_gave_up_after_a_short_run_is_not_refused() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(2)
            .with_start_grace(Duration::ZERO)
            .with_clock(clock);
        let (gate, at) = channel::<()>();
        let (entered, entered_at) = channel();

        let outcome = pool.run_blocking_with(
            gadget("g"),
            move || {
                crate::best_effort::discard(entered.send(()), "the test may be over");
                crate::best_effort::discard(at.recv_timeout(GATE_LIMIT), "an opened gate");
            },
            |_receiver, _probe| {
                entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
                advance(&now, Duration::from_secs(2));
                Err(RecvTimeoutError::Timeout)
            },
        );

        assert_eq!(outcome, Err(ImageDecodeError::TimedOut { hung: true }));
        assert_eq!(pool.replaced(), 0, "a job that ran 2 seconds was replaced");
        let next = pool.spawn_for(gadget("g"), || ());
        assert!(next.is_ok(), "the gadget was refused");
        drop(gate);
        if let Ok(next) = next {
            finished(next);
        }
    }

    #[test]
    fn a_wait_that_gives_up_on_a_queued_job_hands_on_the_turns_of_hung_ones() {
        let (clock, now) = manual_clock();
        let pool = ImagePool::new(1).with_clock(clock);
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let hung = pool
            .spawn_for(website("a.example"), entering(entered, at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");

        let outcome = pool.run_blocking_with(
            website("b.example"),
            || (),
            |_receiver, _probe| {
                advance(&now, HUNG_AFTER + Duration::from_secs(1));
                Err(RecvTimeoutError::Timeout)
            },
        );

        assert_eq!(outcome, Err(ImageDecodeError::TimedOut { hung: false }));
        assert_eq!(pool.replaced(), 1, "the hung job kept its turn");
        assert_eq!(pool.free_turns(), 1);
        drop(gate);
        finished(hung);
    }

    /// Submits a job to `pool` when it is dropped and reports whether the
    /// pool took it.
    struct SubmitsOnDrop {
        pool: &'static ImagePool,
        submitted: Sender<bool>,
    }

    impl Drop for SubmitsOnDrop {
        fn drop(&mut self) {
            let taken = self.pool.spawn_for(website("drop.example"), || ()).is_ok();
            crate::best_effort::discard(self.submitted.send(taken), "the test may be over");
        }
    }

    #[test]
    fn a_cancelled_jobs_closure_may_submit_to_the_pool_as_it_is_dropped() {
        let (clock, now) = manual_clock();
        let pool: &'static ImagePool = Box::leak(Box::new(ImagePool::new(1).with_clock(clock)));
        let (entered, entered_at) = channel();
        let (gate, at) = channel();
        let hung = pool
            .spawn_for(gadget("g"), entering(entered, at))
            .expect("room");
        entered_at.recv_timeout(GATE_LIMIT).expect("the job starts");
        let (submitted, submitted_at) = channel();
        let guard = SubmitsOnDrop { pool, submitted };
        let queued = pool
            .spawn_for(gadget("g"), move || drop(guard))
            .expect("room");

        // The next submit finds the gadget's job hung and cancels its
        // queue. It runs on a thread of its own, so a deadlock fails the
        // test at the timeout instead of hanging it.
        advance(&now, HUNG_AFTER + Duration::from_secs(1));
        std::thread::spawn(move || {
            crate::best_effort::discard(
                pool.spawn_for(gadget("other"), || ()),
                "only the cancellation matters",
            );
        });

        let taken = submitted_at
            .recv_timeout(SHORT)
            .expect("the dropped closure's submit returned");
        assert!(
            taken,
            "the pool refused the submit from the dropped closure"
        );
        assert_eq!(ended_soon(queued), Some(Err(JobEnd::Cancelled)));
        drop(gate);
        finished(hung);
    }
}
