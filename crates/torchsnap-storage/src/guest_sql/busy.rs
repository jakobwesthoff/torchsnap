// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Waiting for a lock on a gadget's database
//
// A statement that finds the database locked waits in SQLite's busy
// handler, where neither the progress handler nor an interrupt looks. The
// host's stores wait up to 5 seconds with `busy_timeout`. A gadget's
// connection waits as long, in short steps, and stops waiting when the
// statement's deadline has passed or the gadget was turned off.
// =========================================================

use std::ffi::{c_int, c_void};
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, ffi};

use super::bounds::{ClockSlot, LockWait};

/// How long a statement waits for a lock in all, as long as the host's own
/// stores wait.
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// How long one step of the wait sleeps.
const STEP_INTERVAL: Duration = Duration::from_millis(10);

/// Waits a step by sleeping it.
pub(crate) struct SleepStep;

impl LockWait for SleepStep {
    fn pause(&self) {
        std::thread::sleep(STEP_INTERVAL);
    }
}

/// Installs the handler on `conn`. It replaces the connection's
/// `busy_timeout`, which shares its place, so `PRAGMA busy_timeout` reads 0
/// afterwards.
///
/// SQLite keeps a plain pointer to `clock` and calls no destructor, so the
/// caller keeps `clock` alive until `conn` has closed.
pub(super) fn install(conn: &Connection, clock: &Arc<ClockSlot>) -> anyhow::Result<()> {
    // SAFETY: the handle is the open connection's; the caller keeps the
    // slot alive for as long as the connection, as documented above.
    let rc = unsafe {
        ffi::sqlite3_busy_handler(
            conn.handle(),
            Some(wait_for_lock),
            Arc::as_ptr(clock).cast_mut().cast::<c_void>(),
        )
    };
    if rc != ffi::SQLITE_OK {
        anyhow::bail!("install the busy handler ({rc})");
    }
    Ok(())
}

/// SQLite calls this each time a statement finds the lock still taken;
/// `count` is how often it called before for this lock. Nonzero means
/// "try again".
unsafe extern "C" fn wait_for_lock(slot: *mut c_void, count: c_int) -> c_int {
    let wait = std::panic::catch_unwind(|| {
        torchsnap_base::panics::recovering(|| {
            // SAFETY: the slot `install` was given, alive while the connection
            // is open.
            let slot = unsafe { &*slot.cast::<ClockSlot>() };
            if let Some(clock) = slot.current()
                && clock.ran_out()
            {
                clock.mark_interrupted();
                return false;
            }
            let waited = STEP_INTERVAL.saturating_mul(u32::try_from(count).unwrap_or(u32::MAX));
            if waited >= LOCK_TIMEOUT {
                return false;
            }
            slot.pause_for_lock();
            true
        })
    });
    c_int::from(wait.unwrap_or(false))
}

#[cfg(test)]
mod tests;
