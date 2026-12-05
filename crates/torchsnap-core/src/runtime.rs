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

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::runtime::{Builder, Handle, Runtime};

use crate::gadget_status::{HostNoteKind, HostNotes};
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
// Within the pool each source of pictures gets a share: places for its
// running jobs (two for a gadget, one for a website) and a short queue. A
// picture that hangs the decoder therefore holds one place and one
// thread, not all of them, and the source's other jobs wait for a free
// place instead of taking the other threads. A job that runs far longer
// than any picture needs counts as hung: it gives its turn back and the
// pool starts a thread in its place, up to `MAX_HUNG` such threads. A hung
// job keeps its place until it ends. A gadget whose places all hold hung
// jobs loses its queue and gets no job until one of them ends or the
// gadget starts again, and its card says so through the `Pictures` host
// note.
// =========================================================

/// The thread name of the image pool.
pub const IMAGE_DECODE_THREAD: &str = "torchsnap-image-decode";

/// How many jobs of [`ImagePool::shared`] run at once.
pub const IMAGE_DECODE_THREADS: usize = 3;

/// How many jobs of one gadget run at once. A gadget with both places
/// busy leaves a turn of [`ImagePool::shared`] to the others.
pub const GADGET_PLACES: usize = 2;

/// The stack of each decode thread.
const IMAGE_DECODE_STACK_BYTES: usize = 8 * 1024 * 1024;

/// How many jobs a pool holds, running and queued, before it refuses
/// more.
pub const MAX_PENDING: usize = 64;

/// How many jobs of one source wait for a free place before the pool
/// refuses the source's next one.
pub const MAX_WAITING_PER_SOURCE: usize = 8;

/// How many hung jobs the pool replaces with a thread of their own. Each
/// keeps its thread until it ends, so this bounds the threads a pool can
/// lose to hanging input; past it, a newly hung job keeps its turn.
pub const MAX_HUNG: usize = 6;

/// How long a job runs before the pool counts it as hung. It equals the
/// app's deadline for a picture, after which nobody waits for the job.
pub const HUNG_AFTER: Duration = Duration::from_secs(15);

/// The `Pictures` note of a gadget with one hung decode.
pub const ONE_PICTURE_HANGS: &str = "A picture has been decoding for over 15 seconds. Until it \
ends, the gadget's pictures decode one at a time.";

/// The `Pictures` note of a gadget whose places both hold a hung decode.
pub const TWO_PICTURES_HANG: &str = "Two pictures have been decoding for over 15 seconds. The \
gadget gets no pictures until one of them ends or you turn the gadget off and on.";

/// What the console says when the last hung decode of a gadget ended.
pub const PICTURES_HUNG_ENDED: &str =
    "The pictures that were decoding for over 15 seconds have ended.";

/// The pool refused a job: it already holds [`MAX_PENDING`] of them, the
/// job's source has [`MAX_WAITING_PER_SOURCE`] waiting, or the source is a
/// gadget whose places all hold hung jobs.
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
    /// A gadget's icon or picture, by gadget id. A gadget runs
    /// [`GADGET_PLACES`] decodes at once and goes on with the others while
    /// one of them hangs.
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
/// a free place and one of the pool's turns is free; until then
/// it waits in the pool's own queues, where cancelling it drops its
/// closure and gives its place back at once. A job that never ends keeps
/// its thread until the process restarts, and its place until its gadget
/// starts again.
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
    scheduler: Arc<Scheduler>,
}

impl<R> PoolJob<R> {
    /// Cancels the job. One that no thread has taken never runs and drops
    /// its closure at once. Returns whether a thread had taken it, in which
    /// case it runs on.
    pub fn cancel(&self) -> bool {
        let taken = self.control.cancel();
        if !taken {
            // The job's place in the pool's count is free now; a source
            // refused for a full pool or queue may try again.
            self.scheduler.bump_freed();
        }
        taken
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
    /// The jobs that hold the share's places, hung ones included.
    running: Vec<RunningJob>,
    waiting: VecDeque<Waiting>,
    /// The share's key is in the pool's `ready` queue.
    in_ready: bool,
}

impl Share {
    fn idle(&self) -> bool {
        self.running.is_empty() && self.waiting.is_empty()
    }

    fn hung(&self) -> usize {
        self.running.iter().filter(|running| running.hung).count()
    }
}

/// How many jobs of the share `key` run at once.
fn places(key: &ShareKey) -> usize {
    match key {
        ShareKey::Source(DecodeSource::Gadget(_)) => GADGET_PLACES,
        ShareKey::Source(DecodeSource::Website(_)) | ShareKey::Own(_) => 1,
    }
}

/// Whether every place of a gadget's share holds a hung job, so a job of
/// it would wait without bound.
fn gadget_blocked(key: &ShareKey, share: &Share) -> bool {
    matches!(key, ShareKey::Source(DecodeSource::Gadget(_)))
        && share.running.len() >= places(key)
        && share.running.iter().all(|running| running.hung)
}

/// Puts `key` at the end of `ready` when its share has a waiting job and
/// a free place and is not in line already.
fn make_ready(ready: &mut VecDeque<ShareKey>, key: &ShareKey, share: &mut Share) {
    if !share.in_ready && !share.waiting.is_empty() && share.running.len() < places(key) {
        share.in_ready = true;
        ready.push_back(key.clone());
    }
}

struct Shares {
    /// Turns no job holds. A turn is the right to run one job that does
    /// not count as hung.
    free_turns: usize,
    /// Hung jobs that gave their turn back and still hold a thread.
    replaced: usize,
    next_id: u64,
    /// Sources with a waiting job and a free place, in the order they
    /// became ready.
    ready: VecDeque<ShareKey>,
    shares: HashMap<ShareKey, Share>,
    /// Hung jobs of a gadget that started again: they left its places and
    /// run on. By id, whether the job gave its turn back.
    detached: HashMap<u64, bool>,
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
    /// Goes up after every change that frees room in the pool.
    freed: tokio::sync::watch::Sender<u64>,
    /// The host notes of each gadget, by id, for its `Pictures` note.
    notes: Mutex<HashMap<String, HostNotes>>,
    /// Held while the notes are brought up to date, so two threads' updates
    /// of one gadget do not overtake each other.
    noting: Mutex<()>,
}

/// What a change of the shares leaves to do outside the lock: jobs to
/// hand to threads, closures of cancelled jobs to drop, gadgets whose
/// note may have changed, and whether room was freed.
#[derive(Default)]
struct AfterLock {
    launches: Vec<Launch>,
    dropped: Vec<Waiting>,
    recheck: Vec<String>,
    freed: bool,
}

impl AfterLock {
    fn run(self, scheduler: &Scheduler) {
        // Cancelling drops a job's closure, whose captures may do anything
        // on drop, submitting to this pool included, so it happens here and
        // never under the lock.
        for waiting in self.dropped {
            waiting.control.cancel();
        }
        for launch in self.launches {
            launch(&scheduler.handle);
        }
        scheduler.update_notes(self.recheck);
        // Last, so a waiter woken by it finds the room free.
        if self.freed {
            scheduler.bump_freed();
        }
    }
}

impl Scheduler {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shares> {
        // The lock is held for queue updates only, never across a job.
        self.shares.lock().expect("shares lock is not poisoned")
    }

    /// Tells the waiters on [`ImagePool::places_freed`] that room freed.
    fn bump_freed(&self) {
        // `send_modify` stores the value also while nobody subscribes, so
        // a receiver taken later compares against it.
        self.freed
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Queues a job for `key`, or refuses it.
    fn submit(&self, key: ShareKey, waiting: Waiting) -> Result<(), PoolRefused> {
        let mut after = AfterLock::default();
        let mut guard = self.lock();
        self.mark_overdue(&mut guard, &mut after);
        let Shares {
            ready,
            shares: by_key,
            ..
        } = &mut *guard;
        let share = by_key.entry(key.clone()).or_default();
        // Cancelled jobs still sit in the queue until their turn; they do
        // not count against the source's share.
        let (kept, cancelled): (VecDeque<_>, VecDeque<_>) = share
            .waiting
            .drain(..)
            .partition(|queued| !queued.control.cancelled());
        share.waiting = kept;
        after.dropped.extend(cancelled);
        let outcome =
            if gadget_blocked(&key, share) || share.waiting.len() >= MAX_WAITING_PER_SOURCE {
                after.dropped.push(waiting);
                Err(PoolRefused)
            } else {
                share.waiting.push_back(waiting);
                make_ready(ready, &key, share);
                Ok(())
            };
        if share.idle() && !share.in_ready {
            by_key.remove(&key);
        }
        self.dispatch(&mut guard, &mut after);
        drop(guard);
        after.run(self);
        outcome
    }

    /// The job `id` of `key` ended: its place frees, and its turn, unless
    /// it gave that back as hung, goes to the next job.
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
        let in_share = by_key.get_mut(key).and_then(|share| {
            let index = share.running.iter().position(|running| running.id == id)?;
            Some((share, index))
        });
        // A job that never reached a thread (refused, or dropped from a
        // queue) ends here too, as its launch closure is dropped; it held
        // no place and no turn, so it frees nothing.
        if let Some((share, index)) = in_share {
            after.freed = true;
            let running = share.running.remove(index);
            if running.turn_returned {
                *replaced -= 1;
            } else {
                *free_turns += 1;
            }
            if running.hung
                && let ShareKey::Source(DecodeSource::Gadget(gadget)) = key
            {
                after.recheck.push(gadget.clone());
            }
            make_ready(ready, key, share);
            if share.idle() && !share.in_ready {
                by_key.remove(key);
            }
        } else if let Some(turn_returned) = detached.remove(&id) {
            after.freed = true;
            if turn_returned {
                *replaced -= 1;
            } else {
                *free_turns += 1;
            }
        }
        self.mark_overdue(&mut shares, &mut after);
        self.dispatch(&mut shares, &mut after);
        drop(shares);
        after.run(self);
    }

    /// Judges every running job by how long it has run, and hands the
    /// turns of the hung ones on.
    fn check_overdue(&self) {
        let mut after = AfterLock::default();
        let mut shares = self.lock();
        self.mark_overdue(&mut shares, &mut after);
        self.dispatch(&mut shares, &mut after);
        drop(shares);
        after.run(self);
    }

    /// The gadget starts again: its hung jobs leave its places and run on
    /// apart, so its next jobs run at once. Jobs that ran too long are
    /// judged first, as no event may have judged them yet.
    fn gadget_started(&self, gadget: &str) {
        let mut after = AfterLock::default();
        let mut shares = self.lock();
        self.mark_overdue(&mut shares, &mut after);
        let key = ShareKey::Source(DecodeSource::Gadget(gadget.to_owned()));
        let Shares {
            ready,
            shares: by_key,
            detached,
            ..
        } = &mut *shares;
        if let Some(share) = by_key.get_mut(&key) {
            let (hung, kept): (Vec<_>, Vec<_>) =
                share.running.drain(..).partition(|running| running.hung);
            share.running = kept;
            detached.extend(hung.into_iter().map(|job| (job.id, job.turn_returned)));
            make_ready(ready, &key, share);
            if share.idle() && !share.in_ready {
                by_key.remove(&key);
            }
        }
        after.freed = true;
        self.dispatch(&mut shares, &mut after);
        drop(shares);
        after.run(self);
    }

    /// Counts every running job that has run for `hung_after` as hung.
    fn mark_overdue(&self, shares: &mut Shares, after: &mut AfterLock) {
        let now = (self.clock)();
        let overdue: Vec<(ShareKey, u64)> = shares
            .shares
            .iter()
            .flat_map(|(key, share)| {
                share.running.iter().filter_map(move |running| {
                    let since = running.control.running_since()?;
                    (!running.hung && now.saturating_duration_since(since) >= self.hung_after)
                        .then(|| (key.clone(), running.id))
                })
            })
            .collect();
        for (key, id) in overdue {
            self.mark(shares, &key, id, after);
        }
    }

    /// Counts job `id` of `key` as hung, once: its turn goes to the next
    /// job while fewer than [`MAX_HUNG`] hung jobs hold a thread, and the
    /// job keeps its place. A gadget whose places then all hold hung jobs
    /// loses its queue. Nothing happens when that job no longer runs, so a
    /// mark cannot fall on the job that took its place.
    fn mark(&self, shares: &mut Shares, key: &ShareKey, id: u64, after: &mut AfterLock) {
        let Shares {
            free_turns,
            replaced,
            shares: by_key,
            ..
        } = shares;
        let Some(share) = by_key.get_mut(key) else {
            return;
        };
        let Some(running) = share
            .running
            .iter_mut()
            .find(|running| running.id == id && !running.hung)
        else {
            return;
        };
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
        let ShareKey::Source(DecodeSource::Gadget(gadget)) = key else {
            return;
        };
        after.recheck.push(gadget.clone());
        if gadget_blocked(key, share) && !share.waiting.is_empty() {
            after.dropped.extend(share.waiting.drain(..));
            after.freed = true;
        }
    }

    /// Hands waiting jobs to threads while turns are free, one job of one
    /// source after the other.
    fn dispatch(&self, shares: &mut Shares, after: &mut AfterLock) {
        let Shares {
            free_turns,
            ready,
            shares: by_key,
            ..
        } = shares;
        while *free_turns > 0 {
            let Some(key) = ready.pop_front() else {
                return;
            };
            let Some(share) = by_key.get_mut(&key) else {
                continue;
            };
            share.in_ready = false;
            if share.running.len() >= places(&key) {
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
                    by_key.remove(&key);
                }
                continue;
            };
            share.running.push(RunningJob {
                id: next.id,
                control: Arc::clone(&next.control),
                hung: false,
                turn_returned: false,
            });
            *free_turns -= 1;
            after.launches.push(next.launch);
            // The job left the queue, so the source has room for another.
            after.freed = true;
            make_ready(ready, &key, share);
        }
    }

    /// Brings the `Pictures` note of each of `gadgets` up to date with the
    /// number of hung jobs in its places. Each note is read from the
    /// shares as they stand, so notes queued by two threads in either order
    /// end on the last state. Notes are written outside the shares' lock:
    /// a note's listeners may call into the pool.
    fn update_notes(&self, mut gadgets: Vec<String>) {
        if gadgets.is_empty() {
            return;
        }
        gadgets.sort_unstable();
        gadgets.dedup();
        let _noting = self.noting.lock().expect("noting lock is not poisoned");
        for gadget in gadgets {
            let Some(notes) = self
                .notes
                .lock()
                .expect("notes lock is not poisoned")
                .get(&gadget)
                .cloned()
            else {
                continue;
            };
            let hung = self
                .lock()
                .shares
                .get(&ShareKey::Source(DecodeSource::Gadget(gadget)))
                .map_or(0, Share::hung);
            // This runs where a job ends, before its waiter gets the
            // output; a panic of a listener must not take that output.
            let noted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::panics::recovering(|| match hung {
                    0 => notes.clear(HostNoteKind::Pictures, PICTURES_HUNG_ENDED),
                    1 => notes.set(HostNoteKind::Pictures, ONE_PICTURE_HANGS),
                    _ => notes.set(HostNoteKind::Pictures, TWO_PICTURES_HANG),
                });
            }));
            crate::best_effort::discard(noted, "a note that failed leaves the pool as it is");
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
                detached: HashMap::new(),
            }),
            handle: runtime.handle().clone(),
            hung_after: HUNG_AFTER,
            clock,
            replacement_limit_logged: AtomicBool::new(false),
            freed: tokio::sync::watch::Sender::new(0),
            notes: Mutex::new(HashMap::new()),
            noting: Mutex::new(()),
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

    /// A counter that goes up after every change that frees room in the
    /// pool: a job's end, hung or not, a cancelled job, a job leaving its
    /// queue, a gadget that starts again. A source whose job the pool
    /// refused marks the counter seen before it submits and tries again
    /// when it goes up; when the counter has gone up, the room is free.
    pub fn places_freed(&self) -> tokio::sync::watch::Receiver<u64> {
        self.scheduler.freed.subscribe()
    }

    /// Sets and clears the `Pictures` note of the gadget `notes` belongs to
    /// as its decodes hang and end. The last one given for a gadget counts.
    pub fn watch_gadget(&self, notes: HostNotes) {
        self.scheduler
            .notes
            .lock()
            .expect("notes lock is not poisoned")
            .insert(notes.gadget_id().to_owned(), notes);
    }

    /// The gadget starts again: its hung decodes leave its places and run
    /// on apart until they end, so its next pictures decode at once.
    pub fn gadget_started(&self, gadget: &str) {
        self.scheduler.gadget_started(gadget);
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
        !self.running_ids(source).is_empty()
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
    /// after the job ended and of what a hang changes.
    #[cfg(test)]
    pub(crate) fn mark_job(&self, source: &DecodeSource, id: u64) {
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
        after.run(&self.scheduler);
    }

    /// The ids of the jobs of `source` that hold its places, for tests.
    #[cfg(test)]
    pub(crate) fn running_ids(&self, source: &DecodeSource) -> Vec<u64> {
        self.scheduler
            .lock()
            .shares
            .get(&ShareKey::Source(source.clone()))
            .map(|share| share.running.iter().map(|running| running.id).collect())
            .unwrap_or_default()
    }

    /// The id of the first job of `source` that holds a place, for tests.
    #[cfg(test)]
    fn running_id(&self, source: &DecodeSource) -> Option<u64> {
        self.running_ids(source).first().copied()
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
                // The place and the turn are given back, and the counter of
                // `places_freed` goes up, before the output is sent, so a
                // waiter that has the output sees the pool without this job.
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
        Ok(PoolJob {
            output,
            control,
            scheduler: Arc::clone(&self.scheduler),
        })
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
#[path = "runtime_tests.rs"]
mod tests;
