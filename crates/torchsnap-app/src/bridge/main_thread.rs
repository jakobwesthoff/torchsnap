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
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, Global};
use torchsnap_core::error::SharedError;

/// How long `ask` waits for the main thread. The Tauri build waits as
/// long for its frontend's snapshot.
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
    /// Whether the caller runs on the foreground thread. The platform's
    /// check in the app; tests replace it, since a test thread is never
    /// the process's main thread.
    on_main_thread: fn() -> bool,
}

impl Global for MainThread {}

/// Creates the queue and keeps it as a global for the start steps after.
pub fn init(cx: &mut App) {
    let main_thread = MainThread::start(cx);
    cx.set_global(main_thread);
}

impl MainThread {
    /// Creates the queue and the foreground task that drains it. Call once
    /// inside GPUI's `run` closure.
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

    /// A queue nobody drains by itself: the returned [`Recorder`] runs the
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
            on_main_thread: torchsnap_platform::is_main_thread,
        };
        (main_thread, receiver)
    }

    /// The same queue with another `ask` timeout, for tests.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The same queue, but every caller counts as the main thread. For
    /// tests of the main-thread paths, since a test thread never is.
    #[cfg(test)]
    pub(crate) fn claiming_the_main_thread(mut self) -> Self {
        self.on_main_thread = || true;
        self
    }

    /// Whether the caller runs on the GPUI foreground thread.
    pub fn is_current(&self) -> bool {
        (self.on_main_thread)()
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
    /// On a timeout the queued closure is cancelled: the foreground skips
    /// it when it gets to it. A closure that had already started when the
    /// timeout fired still runs to its end, and its result is dropped.
    pub fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut App) -> T + Send + 'static,
    ) -> Result<T, BridgeError> {
        if (self.on_main_thread)() {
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

    #[gpui::test]
    fn ask_on_the_main_thread_is_refused_without_queueing(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        let main_thread = main_thread.claiming_the_main_thread();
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
