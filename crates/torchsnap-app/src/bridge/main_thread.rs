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

use std::fmt;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, Global};

/// How long `ask` waits for the main thread. The Tauri build waits as
/// long for its frontend's snapshot.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(2);

type Job = Box<dyn FnOnce(&mut App) + Send>;

/// Why `ask` has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeError {
    /// `ask` was called on the main thread, which would wait for itself.
    OnMainThread,
    /// The foreground task is gone: the app is quitting.
    ShutDown,
    /// The main thread did not answer within the timeout.
    Timeout,
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OnMainThread => "the main thread cannot wait for itself",
            Self::ShutDown => "the app has shut down",
            Self::Timeout => "the app did not answer in time",
        })
    }
}

impl std::error::Error for BridgeError {}

/// A handle to the foreground queue. Cheap to clone and `Send`.
#[derive(Clone)]
pub struct MainThread {
    sender: mpsc::UnboundedSender<Job>,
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
        let (sender, mut receiver) = mpsc::unbounded::<Job>();
        cx.spawn(async move |cx| {
            while let Some(job) = receiver.next().await {
                cx.update(job);
            }
        })
        .detach();
        Self { sender }
    }

    /// Runs `f` on the GPUI foreground without waiting. Dropped silently
    /// once the app has shut down.
    pub fn post(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        self.sender.unbounded_send(Box::new(f)).ok();
    }

    /// Runs `f` on the GPUI foreground and waits up to [`ASK_TIMEOUT`] for
    /// its result.
    pub fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut App) -> T + Send + 'static,
    ) -> Result<T, BridgeError> {
        if torchsnap_platform::is_main_thread() {
            return Err(BridgeError::OnMainThread);
        }
        let (reply, answer) = std_mpsc::channel();
        self.sender
            .unbounded_send(Box::new(move |cx| {
                reply.send(f(cx)).ok();
            }))
            .map_err(|_| BridgeError::ShutDown)?;
        // TODO: drop a closure whose asker timed out before it runs (F6).
        #[expect(
            clippy::disallowed_methods,
            reason = "`ask` is the one call that waits for the main thread; it runs off it"
        )]
        let answer = answer.recv_timeout(ASK_TIMEOUT);
        answer.map_err(|error| match error {
            std_mpsc::RecvTimeoutError::Timeout => BridgeError::Timeout,
            std_mpsc::RecvTimeoutError::Disconnected => BridgeError::ShutDown,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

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

    // An `ask` answered across threads cannot run under GPUI's test
    // scheduler, which fails a test on work from a foreign thread.
    // TODO: test it with `MainThread::recording()` (F6).

    #[gpui::test]
    fn ask_after_shutdown_reports_it(cx: &mut TestAppContext) {
        let (sender, receiver) = mpsc::unbounded::<Job>();
        drop(receiver);
        let main_thread = MainThread { sender };
        let answer = std::thread::spawn(move || main_thread.ask(|_| ()))
            .join()
            .expect("the asker did not panic");
        assert_eq!(answer, Err(BridgeError::ShutDown));
        cx.run_until_parked();
    }
}
