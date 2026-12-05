// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stack of a record: where in the code it was written.
//!
//! Capturing a stack is unwinding the frames of the calling thread, a few
//! tens of microseconds; turning it into text (resolving the symbols) is
//! far dearer and happens only when somebody reads the stack. A [`Stack`]
//! therefore holds the capture unresolved and resolves on its first
//! [`text`](Stack::text), off the thread that logs.
//!
//! std takes one process-wide lock for capturing and for resolving. While a
//! thread resolves, every capture would wait for it, and the thread that
//! logs may be the main thread. So [`Stack::capture_for`] returns nothing
//! while any thread resolves, and the record is stored without a stack.

use std::backtrace::Backtrace;
use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use super::record::Level;
use crate::panics::{self, BacktraceGuard};

/// How many threads are resolving a stack right now.
static RESOLVING: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// How many stacks this thread resolved to text, for tests that look
    /// at where a resolution happens.
    static RESOLVED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

thread_local! {
    /// How many stacks this thread captured, for tests that count. A
    /// thread's own count cannot be moved by a test on another thread.
    static CAPTURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Error records that may capture a stack per second.
pub const ERROR_CAPTURES_PER_SECOND: u32 = 20;

/// Warn records that may capture a stack per second. Dependencies warn
/// often, and a flood of them must not use up the share of the errors.
pub const WARN_CAPTURES_PER_SECOND: u32 = 5;

/// A count of events in the current second, in one word: the second in
/// the upper half, the count in the lower. A second that lost a race
/// declines the event instead of retrying.
pub struct SecondWindow {
    packed: AtomicU64,
    limit: u32,
}

impl SecondWindow {
    pub const fn new(limit: u32) -> Self {
        Self {
            packed: AtomicU64::new(0),
            limit,
        }
    }

    /// Whether one more event fits into `second`. `second` is never 0.
    pub fn admit(&self, second: u32) -> bool {
        let current = self.packed.load(Ordering::Relaxed);
        let (seen, count) = ((current >> 32) as u32, current as u32);
        let next = if seen != second {
            (u64::from(second) << 32) | 1
        } else if count < self.limit {
            current + 1
        } else {
            return false;
        };
        self.packed
            .compare_exchange(current, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }
}

/// How many captures each level may take per second. One budget belongs
/// to one writer of records (the collector, the app's logger), not to the
/// process, so a test that logs many errors takes no capture from another.
pub struct CaptureBudget {
    errors: SecondWindow,
    warns: SecondWindow,
}

impl CaptureBudget {
    pub const fn new() -> Self {
        Self {
            errors: SecondWindow::new(ERROR_CAPTURES_PER_SECOND),
            warns: SecondWindow::new(WARN_CAPTURES_PER_SECOND),
        }
    }

    fn window(&self, level: Level) -> Option<&SecondWindow> {
        match level {
            Level::Error => Some(&self.errors),
            Level::Warn => Some(&self.warns),
            _ => None,
        }
    }
}

impl Default for CaptureBudget {
    fn default() -> Self {
        Self::new()
    }
}

/// Seconds since the first call, plus one, so that no second is 0.
fn now_second() -> u32 {
    static START: OnceLock<Instant> = OnceLock::new();
    let seconds = START.get_or_init(Instant::now).elapsed().as_secs();
    u32::try_from(seconds).unwrap_or(u32::MAX - 1) + 1
}

/// Ends the count of resolving threads, also by unwinding.
struct Resolving;

impl Resolving {
    fn begin() -> Self {
        RESOLVING.fetch_add(1, Ordering::SeqCst);
        Resolving
    }
}

impl Drop for Resolving {
    fn drop(&mut self) {
        RESOLVING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// An unresolved capture of the stack of one thread. Cheap to clone.
#[derive(Clone)]
pub struct Stack(Arc<Backtrace>);

impl Stack {
    /// The stack of the calling thread, for a record of `level`, or `None`
    /// when `budget` has no captures of this level left in the second, when a thread
    /// resolves a stack, or when this thread is inside std's backtrace
    /// code. Only error and warn records carry a stack.
    pub fn capture_for(level: Level, budget: &CaptureBudget) -> Option<Self> {
        Self::capture_within(budget.window(level)?, now_second())
    }

    fn capture_within(window: &SecondWindow, second: u32) -> Option<Self> {
        if RESOLVING.load(Ordering::SeqCst) > 0 || panics::in_backtrace() {
            return None;
        }
        window.admit(second).then(Self::capture_unbudgeted)
    }

    /// The stack of the calling thread without asking any budget: for the
    /// panic hook, which captures once per panic.
    pub fn capture_unbudgeted() -> Self {
        let _inside = BacktraceGuard::enter();
        CAPTURED.with(|count| count.set(count.get() + 1));
        // Forced: `RUST_BACKTRACE` is unset in a launched app.
        Self(Arc::new(Backtrace::force_capture()))
    }

    /// How many times the calling thread turned a stack into text so far.
    pub fn resolved_by_this_thread() -> usize {
        RESOLVED.with(std::cell::Cell::get)
    }

    /// How many stacks the calling thread captured so far.
    pub fn captured_by_this_thread() -> usize {
        CAPTURED.with(std::cell::Cell::get)
    }

    /// The frames as text, one frame per line followed by its source
    /// position when the build has one. The first call resolves the
    /// symbols and is slow; later calls reuse the result. Call it off the
    /// threads that log or draw.
    pub fn text(&self) -> String {
        RESOLVED.with(|count| count.set(count.get() + 1));
        let _resolving = Resolving::begin();
        let _inside = BacktraceGuard::enter();
        self.0.to_string()
    }
}

impl fmt::Debug for Stack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Stack(captured)")
    }
}

/// Two stacks are equal when they are the same capture.
impl PartialEq for Stack {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Stack {}

/// Tests that resolve a stack or expect a capture take this lock: a
/// resolution in another test would make the capture decline.
#[cfg(test)]
pub(crate) fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
#[path = "stack_tests.rs"]
mod tests;
