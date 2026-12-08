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
//! the control channel is on: a stamp site pays one relaxed atomic load
//! otherwise, and builds no detail.
//!
//! Tests that switch recording on share this state with every test of the
//! process, so they run under nextest, one process per test.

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

static ENABLED: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Instant> = OnceLock::new();
static RING: Mutex<Ring> = Mutex::new(Ring::new(CAPACITY));

fn ring() -> std::sync::MutexGuard<'static, Ring> {
    RING.lock().expect("no code panics while it holds the ring")
}

/// Records `step` now, with the detail `detail` builds. While recording is
/// off, nothing is built or kept.
pub fn record(step: Step, detail: impl FnOnce() -> Detail) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let start = *START.get_or_init(Instant::now);
    let at_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
    let detail = detail();
    ring().push(at_us, step, detail);
}

/// Switches recording. Switching it off forgets the steps kept, so a
/// channel that stays off holds no query text.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        ring().clear();
    }
}

/// The steps after `since`, as `view.trace` answers them.
pub fn read(since: Option<u64>) -> Result<Answer, ControlError> {
    ring()
        .read(since)
        .map_err(|ahead| ControlError::InvalidState {
            message: format!(
                "'since' is {} but the newest step is {}; leave it out to read from the start",
                ahead.since, ahead.newest
            ),
        })
}

#[cfg(test)]
#[path = "view_trace_tests.rs"]
mod tests;
