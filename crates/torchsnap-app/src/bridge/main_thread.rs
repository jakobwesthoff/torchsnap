// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The way from any thread into the GPUI foreground.
//!
//! Core calls `ShellServices` and `ControlHost` synchronously from its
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
use torchsnap_base::error::SharedError;

/// How long `ask` waits for the main thread.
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
    TimedOut,
    /// A `call` or `call_blocking` job panicked or was cancelled by core's
    /// runtime shutting down.
    #[error("a background task failed")]
    TaskFailed,
    /// The image pool held too many jobs to take another.
    #[error("the image pool is full")]
    PoolFull,
}

/// A model keeps a bridge failure as the cause of a
/// [`PortError`](crate::ports::PortError) without a conversion of its own.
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
    /// Set once when quit starts; from
    /// then on nothing new reaches the foreground.
    closing: Arc<AtomicBool>,
    timeout: Duration,
    /// The thread that created the queue, which is the GPUI foreground:
    /// `start` runs inside GPUI's `run` closure, and a test's
    /// `recording()` queue treats the test's own thread as its foreground.
    foreground: ThreadId,
}

impl Global for MainThread {}

/// Creates the queue and keeps it as a global for the steps of the start
/// after it.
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
        torchsnap_base::best_effort::discard(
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
    /// caller that gets [`BridgeError::TimedOut`] therefore does not know
    /// whether `f` ran.
    pub fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut App) -> T + Send + 'static,
    ) -> Result<T, BridgeError> {
        self.ask_deferred(move |cx, reply| reply.send(f(cx)))
    }

    /// Like [`ask`](Self::ask), for an answer the foreground has only on a
    /// later turn, such as a window that opens on the next one: `f` gets
    /// the [`Reply`] and sends it when the answer is there. The wait and
    /// its timeout are the same as `ask`'s. A reply dropped unsent fails
    /// the ask with [`BridgeError::ShuttingDown`].
    pub fn ask_deferred<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut App, Reply<T>) + Send + 'static,
    ) -> Result<T, BridgeError> {
        self.ask_deferred_within(self.timeout, f)
    }

    /// Like [`ask_deferred`](Self::ask_deferred), for an answer that may
    /// take longer than [`ASK_TIMEOUT`], such as the end of a gadget's
    /// action. The caller's thread is blocked for up to `timeout`.
    pub fn ask_deferred_within<T: Send + 'static>(
        &self,
        timeout: Duration,
        f: impl FnOnce(&mut App, Reply<T>) + Send + 'static,
    ) -> Result<T, BridgeError> {
        if self.is_current() {
            return Err(BridgeError::OnMainThread);
        }
        if self.is_closing() {
            return Err(BridgeError::ShuttingDown);
        }
        let (sender, answer) = std_mpsc::channel();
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
                f(cx, Reply { sender });
            }))
            .map_err(|_| BridgeError::ShuttingDown)?;
        #[expect(
            clippy::disallowed_methods,
            reason = "`ask_deferred_within`, under `ask`, is the one call that waits for the main thread; it runs off it"
        )]
        let answer = answer.recv_timeout(timeout);
        answer.map_err(|error| match error {
            std_mpsc::RecvTimeoutError::Timeout => {
                cancelled.store(true, Ordering::SeqCst);
                BridgeError::TimedOut
            }
            std_mpsc::RecvTimeoutError::Disconnected => BridgeError::ShuttingDown,
        })
    }
}

/// The answer to a [`MainThread::ask_deferred`], sent once from the
/// foreground.
pub struct Reply<T> {
    sender: std_mpsc::Sender<T>,
}

impl<T> Reply<T> {
    /// Hands `value` to the waiting caller. A caller that timed out is no
    /// longer waiting, and the value is dropped.
    pub fn send(self, value: T) {
        torchsnap_base::best_effort::discard(self.sender.send(value), "the receiver may be gone");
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
#[path = "main_thread_tests.rs"]
mod tests;
