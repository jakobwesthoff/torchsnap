// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The way from any thread into the GPUI foreground.
//!
//! Core calls `HostServices` and `ControlHost` synchronously from its
//! tokio threads, the platform reports hotkeys and tray clicks from
//! whatever thread the OS uses, while all GPUI state lives on the main
//! thread and is `!Send`. Each such call becomes a closure on one queue
//! that a foreground task drains; calls that need an answer wait for it
//! with a timeout.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::thread::{self, ThreadId};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, Global};
use torchsnap_core::error::SharedError;

/// How long `ask` waits for the main thread, the same wait the 0.16
/// launcher snapshot had.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(2);

type Job = Box<dyn FnOnce(&mut App) + Send>;

/// Why a crossing between the threads has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BridgeError {
    /// `ask` was called on the main thread, which would wait for itself.
    #[error("the main thread cannot wait for itself")]
    OnMainThread,
    /// The app is quitting, or the foreground task is gone.
    #[error("the app is shutting down")]
    ShuttingDown,
    /// The main thread did not answer within the timeout.
    #[error("the app did not answer in time")]
    Timeout,
    /// A `call` or `call_blocking` job panicked or was cancelled by core's
    /// runtime shutting down.
    #[error("a background task failed")]
    TaskFailed,
    /// The image pool held too many jobs to take another.
    #[error("the image pool is full")]
    PoolFull,
}

/// A model keeps a bridge failure as the cause of a [`PortError`]
/// (`crate::ports::PortError`) without a conversion of its own.
impl From<BridgeError> for SharedError {
    fn from(error: BridgeError) -> Self {
        Self::new(error)
    }
}

/// A handle to the foreground queue. Cheap to clone and `Send`. Clones
/// share the queue and the closing state.
#[derive(Clone)]
pub struct MainThread {
    sender: mpsc::UnboundedSender<Job>,
    /// Set once when quit starts (section 5.6 of the architecture); from
    /// then on nothing new reaches the foreground.
    closing: Arc<AtomicBool>,
    timeout: Duration,
    /// The thread that created the queue, which is the GPUI foreground:
    /// `start` runs inside GPUI's `run` closure, and a test's
    /// `recording()` queue treats the test's own thread as its foreground.
    foreground: ThreadId,
}

impl Global for MainThread {}

/// Creates the queue and keeps it as a global for the start steps after.
pub fn init(cx: &mut App) {
    let main_thread = MainThread::start(cx);
    cx.set_global(main_thread);
}

impl MainThread {
    /// Creates the queue and the foreground task that drains it. Call once
    /// inside GPUI's `run` closure: the calling thread becomes the
    /// queue's foreground thread.
    pub fn start(cx: &mut App) -> Self {
        let (main_thread, mut receiver) = Self::channel();
        cx.spawn(async move |cx| {
            while let Some(job) = receiver.next().await {
                cx.update(job);
            }
        })
        .detach();
        main_thread
    }

    /// A queue nobody drains by itself, whose foreground is the calling
    /// thread. The returned [`Recorder`] runs the
    /// closures when a test asks it to, and counts them. Under GPUI's test
    /// scheduler this is how an `ask` from another thread gets answered,
    /// since the scheduler fails a test that wakes its foreground from a
    /// foreign thread.
    pub fn recording() -> (Self, Recorder) {
        let (main_thread, receiver) = Self::channel();
        (
            main_thread,
            Recorder {
                receiver,
                received: 0,
            },
        )
    }

    fn channel() -> (Self, mpsc::UnboundedReceiver<Job>) {
        let (sender, receiver) = mpsc::unbounded::<Job>();
        let main_thread = Self {
            sender,
            closing: Arc::new(AtomicBool::new(false)),
            timeout: ASK_TIMEOUT,
            foreground: thread::current().id(),
        };
        (main_thread, receiver)
    }

    /// The same queue with another `ask` timeout, for tests.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Whether the caller runs on the thread that created this queue, the
    /// GPUI foreground.
    pub fn is_current(&self) -> bool {
        thread::current().id() == self.foreground
    }

    /// Enters the closing state: `ask` fails with
    /// [`BridgeError::ShuttingDown`] at once and `post` drops its closure.
    /// Closures already queued still run if the foreground gets to them.
    pub fn begin_closing(&self) {
        self.closing.store(true, Ordering::SeqCst);
    }

    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    /// Runs `f` on the GPUI foreground without waiting. Dropped silently
    /// once the app is closing.
    pub fn post(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        if self.is_closing() {
            return;
        }
        torchsnap_core::best_effort::discard(
            self.sender.unbounded_send(Box::new(f)),
            "the receiver may be gone",
        );
    }

    /// Runs `f` on the GPUI foreground and waits up to [`ASK_TIMEOUT`] for
    /// its result.
    ///
    /// The wait blocks the calling thread, so call `ask` from the blocking
    /// pool or from a plain thread. Never call it from an async task, which
    /// would park an executor thread for as long as the foreground is busy,
    /// and never from the foreground itself, where it fails with
    /// [`BridgeError::OnMainThread`].
    ///
    /// On a timeout the queued closure is cancelled: the foreground skips
    /// it when it gets to it. A closure that had already started when the
    /// timeout fired still runs to its end, and its result is dropped. A
    /// caller that gets [`BridgeError::Timeout`] therefore does not know
    /// whether `f` ran.
    pub fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut App) -> T + Send + 'static,
    ) -> Result<T, BridgeError> {
        if self.is_current() {
            return Err(BridgeError::OnMainThread);
        }
        if self.is_closing() {
            return Err(BridgeError::ShuttingDown);
        }
        let (reply, answer) = std_mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let skip = cancelled.clone();
        #[expect(
            clippy::map_err_ignore,
            reason = "the send fails only when the receiver is gone, which is the shutdown the error names"
        )]
        self.sender
            .unbounded_send(Box::new(move |cx| {
                if skip.load(Ordering::SeqCst) {
                    return;
                }
                torchsnap_core::best_effort::discard(reply.send(f(cx)), "the receiver may be gone");
            }))
            .map_err(|_| BridgeError::ShuttingDown)?;
        #[expect(
            clippy::disallowed_methods,
            reason = "`ask` is the one call that waits for the main thread; it runs off it"
        )]
        let answer = answer.recv_timeout(self.timeout);
        answer.map_err(|error| match error {
            std_mpsc::RecvTimeoutError::Timeout => {
                cancelled.store(true, Ordering::SeqCst);
                BridgeError::Timeout
            }
            std_mpsc::RecvTimeoutError::Disconnected => BridgeError::ShuttingDown,
        })
    }
}

/// The receiving end of [`MainThread::recording`].
pub struct Recorder {
    receiver: mpsc::UnboundedReceiver<Job>,
    received: usize,
}

impl Recorder {
    /// How many closures reached the queue and were taken from it so far.
    pub fn received(&self) -> usize {
        self.received
    }

    /// Runs every closure queued right now, in order. Returns how many.
    pub fn run_pending(&mut self, cx: &mut App) -> usize {
        let mut ran = 0;
        while let Ok(job) = self.receiver.try_recv() {
            self.received += 1;
            ran += 1;
            job(cx);
        }
        ran
    }

    /// Waits for the next closure and runs it. False when every
    /// `MainThread` clone is gone. For tests whose closure comes from
    /// another thread, such as an `ask`.
    pub fn run_next(&mut self, cx: &mut App) -> bool {
        match futures::executor::block_on(self.receiver.next()) {
            Some(job) => {
                self.received += 1;
                job(cx);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn posted_closures_run_on_the_foreground_in_order(cx: &mut TestAppContext) {
        let main_thread = cx.update(MainThread::start);
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        for index in 0..3 {
            let order = order.clone();
            main_thread.post(move |_| {
                order.lock().expect("no panics while held").push(index);
            });
        }
        cx.run_until_parked();
        assert_eq!(*order.lock().expect("no panics while held"), [0, 1, 2]);
    }

    #[gpui::test]
    fn ask_off_the_main_thread_returns_the_closures_answer(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        let asker = std::thread::spawn(move || main_thread.ask(|_| 42));
        assert!(cx.update(|cx| recorder.run_next(cx)));
        assert_eq!(asker.join().expect("the asker did not panic"), Ok(42));
    }

    /// Whether `main_thread` counts the calling thread as its foreground,
    /// asked from another thread. The scope lends the queue instead of
    /// moving a clone there: dropping the last sender on a foreign thread
    /// would wake the foreground's drain task from it, which the test
    /// scheduler rejects.
    fn is_current_elsewhere(main_thread: &MainThread) -> bool {
        std::thread::scope(|scope| {
            scope
                .spawn(|| main_thread.is_current())
                .join()
                .expect("the probe did not panic")
        })
    }

    #[gpui::test]
    fn a_queue_started_on_the_foreground_reports_it_as_current(cx: &mut TestAppContext) {
        let main_thread = cx.update(MainThread::start);
        assert!(main_thread.is_current());
        assert!(!is_current_elsewhere(&main_thread));

        let from_a_foreground_task = Arc::new(AtomicBool::new(false));
        let seen = from_a_foreground_task.clone();
        let probe = main_thread.clone();
        cx.update(|cx| {
            cx.spawn(async move |_| seen.store(probe.is_current(), Ordering::SeqCst))
                .detach();
        });
        cx.run_until_parked();
        assert!(from_a_foreground_task.load(Ordering::SeqCst));
    }

    #[gpui::test]
    fn ask_on_the_foreground_fails_at_once_instead_of_waiting_for_itself(cx: &mut TestAppContext) {
        let main_thread = cx
            .update(MainThread::start)
            .with_timeout(Duration::from_millis(500));
        assert_eq!(main_thread.ask(|_| ()), Err(BridgeError::OnMainThread));
    }

    #[gpui::test]
    fn each_queue_knows_the_thread_it_was_created_on(_cx: &mut TestAppContext) {
        let (here, _recorder_here) = MainThread::recording();
        let (there, creator_sees_it) = std::thread::spawn(|| {
            let (there, _recorder) = MainThread::recording();
            let creator_sees_it = there.is_current();
            (there, creator_sees_it)
        })
        .join()
        .expect("the creator did not panic");

        assert!(here.is_current());
        assert!(!there.is_current());
        assert!(creator_sees_it);
        assert!(!is_current_elsewhere(&here));
    }

    #[gpui::test]
    fn ask_on_the_main_thread_is_refused_without_queueing(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        assert_eq!(main_thread.ask(|_| ()), Err(BridgeError::OnMainThread));
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
    }

    #[gpui::test]
    fn a_timed_out_ask_cancels_its_closure(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        let main_thread = main_thread.with_timeout(Duration::from_millis(20));
        let ran = Arc::new(AtomicUsize::new(0));
        let counted = ran.clone();
        let answer = std::thread::spawn(move || {
            main_thread.ask(move |_| {
                counted.fetch_add(1, Ordering::SeqCst);
            })
        })
        .join()
        .expect("the asker did not panic");
        assert_eq!(answer, Err(BridgeError::Timeout));

        // The foreground reaches the closure only after the timeout.
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
        assert_eq!(ran.load(Ordering::SeqCst), 0, "the closure was skipped");
    }

    /// The outcome of an `ask` that timed out is unknown to its caller: a
    /// closure the foreground had already started runs to its end.
    ///
    /// The closure runs on the test's thread and waits for a release that
    /// only the asker sends, after its `ask` has given up, so the order of
    /// the steps comes from the channels. What stays is the start of the
    /// closure before the timeout; the timeout is long against the
    /// microseconds the foreground needs, and a closure that was skipped
    /// instead fails the test at the assertion on `finished`.
    #[gpui::test]
    fn a_closure_that_started_before_the_timeout_runs_to_its_end(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        let main_thread = main_thread.with_timeout(Duration::from_millis(500));
        let (release, released) = std_mpsc::channel::<()>();
        let finished = Arc::new(AtomicBool::new(false));
        let done = finished.clone();
        let asker = std::thread::spawn(move || {
            let answer = main_thread.ask(move |_| {
                // Holds the closure open until the asker has given up.
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the closure waits for the asker to time out; the bound only stops a broken test"
                )]
                let released = released.recv_timeout(Duration::from_secs(10));
                released.expect("the asker released the closure");
                done.store(true, Ordering::SeqCst);
            });
            release.send(()).expect("the closure waits");
            answer
        });

        assert!(cx.update(|cx| recorder.run_next(cx)));

        assert_eq!(
            asker.join().expect("the asker did not panic"),
            Err(BridgeError::Timeout)
        );
        assert!(
            finished.load(Ordering::SeqCst),
            "the closure ran to its end"
        );
    }

    #[gpui::test]
    fn while_closing_ask_fails_at_once_and_post_drops_its_closure(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        main_thread.clone().begin_closing();
        assert!(main_thread.is_closing());

        main_thread.post(|_| {});
        let asker = main_thread.clone();
        let answer = std::thread::spawn(move || asker.ask(|_| ()))
            .join()
            .expect("the asker did not panic");

        assert_eq!(answer, Err(BridgeError::ShuttingDown));
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
        assert_eq!(recorder.received(), 0);
    }

    #[gpui::test]
    fn ask_after_the_foreground_is_gone_reports_shutting_down(cx: &mut TestAppContext) {
        let (main_thread, recorder) = MainThread::recording();
        drop(recorder);
        let answer = std::thread::spawn(move || main_thread.ask(|_| ()))
            .join()
            .expect("the asker did not panic");
        assert_eq!(answer, Err(BridgeError::ShuttingDown));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_recorder_counts_what_reached_it(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        main_thread.post(|_| {});
        main_thread.post(|_| {});
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 2);
        assert_eq!(recorder.received(), 2);
    }
}
