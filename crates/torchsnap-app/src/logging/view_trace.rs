// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The steps of a gadget view's round trip, stamped on one monotonic clock
//! and kept for the control channel's `view.trace`.
//!
//! A keystroke in a view passes the launcher's main thread, the gadget's
//! lane (a tokio task and the WASM call) and the main thread again, where
//! the tree is laid out and drawn. Each hop records a step here. The log
//! file stamps its lines to the second, so this ring is where a client can
//! read what each hop cost.
//!
//! The ring is process-wide because the lane's forwarding task records from
//! a thread that holds no reference to the launcher. It records only while
//! the control channel and its View trace switch are both on: a stamp site
//! pays one relaxed atomic load otherwise, and builds no detail.
//!
//! Under `cfg(test)` each thread has its own state. libtest runs the tests
//! of one binary on parallel threads of one process, and a test that
//! switches recording on would otherwise record the steps of every launcher
//! test running beside it. A gpui test runs on its own thread, so it sees
//! only its own steps.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use torchsnap_control::handler::ControlError;
use torchsnap_control::view_trace::{Answer, Ring};
pub use torchsnap_control::view_trace::{Detail, Step};

/// A client reads the ring after each keystroke has settled, so a few
/// hundred steps hold many keystrokes. A burst of frames from an animation
/// pushes the oldest steps out, and `view.trace` reports how many.
const CAPACITY: usize = 512;

struct Trace {
    enabled: AtomicBool,
    start: OnceLock<Instant>,
    ring: Mutex<Ring>,
}

impl Trace {
    const fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            start: OnceLock::new(),
            ring: Mutex::new(Ring::new(CAPACITY)),
        }
    }

    fn ring(&self) -> std::sync::MutexGuard<'_, Ring> {
        self.ring
            .lock()
            .expect("no code panics while it holds the ring")
    }
}

#[cfg(not(test))]
static TRACE: Trace = Trace::new();

#[cfg(test)]
thread_local! {
    static TRACE: Trace = const { Trace::new() };
}

#[cfg(not(test))]
fn with_trace<R>(use_trace: impl FnOnce(&Trace) -> R) -> R {
    use_trace(&TRACE)
}

#[cfg(test)]
fn with_trace<R>(use_trace: impl FnOnce(&Trace) -> R) -> R {
    TRACE.with(use_trace)
}

/// Records `step` now, with the detail `detail` builds. While recording is
/// off, nothing is built or kept.
pub fn record(step: Step, detail: impl FnOnce() -> Detail) {
    with_trace(|trace| {
        if !trace.enabled.load(Ordering::Relaxed) {
            return;
        }
        let start = *trace.start.get_or_init(Instant::now);
        let at_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
        let detail = detail();
        trace.ring().push(at_us, step, detail);
    });
}

/// Switches recording. Switching it off forgets the steps kept, so a
/// trace that stays off holds no query text.
pub fn set_enabled(enabled: bool) {
    with_trace(|trace| {
        trace.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            trace.ring().clear();
        }
    });
}

/// Whether steps are recorded now.
pub fn is_enabled() -> bool {
    with_trace(|trace| trace.enabled.load(Ordering::Relaxed))
}

/// The steps after `since`, as `view.trace` answers them.
pub fn read(since: Option<u64>) -> Result<Answer, ControlError> {
    with_trace(|trace| trace.ring().read(since)).map_err(|ahead| ControlError::InvalidState {
        message: format!(
            "'since' is {} but the newest step is {}; leave it out to read from the start",
            ahead.since, ahead.newest
        ),
    })
}

#[cfg(test)]
#[path = "view_trace_tests.rs"]
mod tests;
